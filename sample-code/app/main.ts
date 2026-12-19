import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import express, { type NextFunction, type Request, type Response, type Express } from "express";
import { loadSettings, sandboxClientConfig, type Settings } from "./config.js";
import { mountStatic } from "./static.js";
import type { Server } from "node:http";
import { EventHub } from "./events.js";
import { createProxy, GrantStore } from "./proxy.js";
import { openAchlDb } from "./achl/db.js";
import { achlPolicy } from "./achl/routes-policy.js";
import { errorHandler, providerRouter } from "./providers.js";
import { createSandboxClient, type SandboxClient } from "./sandbox.js";
import type { SocketFactory } from "./agent.js";
import { isLiveRun, RunLifecycle, RunService, sessionRouter } from "./runs.js";
import { ProviderStore } from "./store.js";

export type { Settings } from "./config.js";

export interface AppOptions {
  startRun?: (sessionId: string) => unknown;
  stopRun?: (sessionId: string) => void;
  heartbeatMs?: number;
  interactionDeadlineMs?: number;
  // React build directory; false disables. Default: <sample-code>/web/dist when it exists.
  staticDir?: string | false;
}

const DEFAULT_WEB_DIST = resolve(dirname(fileURLToPath(import.meta.url)), "../web/dist");

const LOOPBACK_HOSTNAMES = new Set(["127.0.0.1", "localhost", "[::1]"]);
const SESSION_COOKIE = "agent_session";

function digest(value: string): Buffer {
  return createHash("sha256").update(value, "utf8").digest();
}

// Constant-time comparison of fixed-length digests (no length leak).
function sameSecret(candidate: string, expected: string): boolean {
  return timingSafeEqual(digest(candidate), digest(expected));
}

function readCookie(req: Request, name: string): string | undefined {
  for (const part of (req.headers.cookie ?? "").split(";")) {
    const [key, ...rest] = part.trim().split("=");
    if (key === name) return rest.join("=");
  }
  return undefined;
}

// Management listener is loopback-only: validate Host and, when present, same-origin Origin.
function hostAndOriginGuard(req: Request, res: Response, next: NextFunction): void {
  const host = req.headers.host ?? "";
  let hostname: string;
  try {
    hostname = new URL("http://" + host).hostname;
  } catch {
    res.status(403).json({ error: "forbidden_host" });
    return;
  }
  if (!LOOPBACK_HOSTNAMES.has(hostname)) {
    res.status(403).json({ error: "forbidden_host" });
    return;
  }
  if (req.headers.origin !== undefined && req.headers.origin !== "http://" + host) {
    res.status(403).json({ error: "forbidden_origin" });
    return;
  }
  next();
}

export function createApp(
  settings: Settings,
  store = new ProviderStore(settings.dbPath, settings.masterKey, settings),
  options: AppOptions = {},
): Express {
  const sessions = new Set<string>();
  const hub = new EventHub(store, options.heartbeatMs);
  const runs = new RunService(store, hub, options.startRun ?? (() => undefined), options.interactionDeadlineMs, options.stopRun);
  const app = express();
  app.disable("x-powered-by");
  app.use(hostAndOriginGuard);
  const parseJson = express.json({ limit: "64kb" });

  app.post("/api/login", parseJson, (req, res) => {
    const token: unknown = req.body?.token;
    if (typeof token !== "string" || !sameSecret(token, settings.operatorToken)) {
      res.status(401).json({ error: "unauthorized" });
      return;
    }
    const sid = randomBytes(32).toString("hex");
    sessions.add(sid);
    res.setHeader("Set-Cookie", `${SESSION_COOKIE}=${sid}; HttpOnly; SameSite=Strict; Path=/`);
    res.json({ ok: true });
  });

  app.use("/api", (req, res, next) => {
    const auth = req.headers.authorization ?? "";
    const bearer = auth.startsWith("Bearer ") ? auth.slice("Bearer ".length) : undefined;
    const cookie = readCookie(req, SESSION_COOKIE);
    const ok =
      (bearer !== undefined && sameSecret(bearer, settings.operatorToken)) ||
      (cookie !== undefined && sessions.has(cookie));
    if (!ok) {
      res.status(401).json({ error: "unauthorized" });
      return;
    }
    next();
  });
  app.use("/api", parseJson);

  app.use("/api/providers", providerRouter(store, settings));
  app.use("/api/agent/sessions", sessionRouter(runs, store, hub));
  app.use("/api", (_req, res) => {
    res.status(404).json({ error: "not_found" });
  });
  const staticDir = options.staticDir === undefined ? DEFAULT_WEB_DIST : options.staticDir;
  if (staticDir !== false && existsSync(staticDir)) mountStatic(app, staticDir);
  app.use(errorHandler);
  app.locals.store = store;
  app.locals.runs = runs;
  app.locals.hub = hub;
  return app;
}

export interface StartDeps {
  // Tests inject a fake; production builds the OpenSandbox client from settings.
  sandbox?: SandboxClient;
  socketFactory?: SocketFactory;
  clock?: () => number;
  retryMs?: number;
  startupMs?: number;
  totalMs?: number;
}

// One lifecycle for both listeners: management on loopback, model proxy on its own port.
export function startServers(
  settings: Settings,
  grants = new GrantStore(),
  isLive?: (runId: string) => boolean,
  deps: StartDeps = {},
): { close: () => Promise<void>; servers: Server[] } {
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  let lifecycle!: RunLifecycle;
  const app = createApp(settings, store, {
    startRun: (id) => lifecycle.startRun(id),
    stopRun: (id) => lifecycle.stop(id),
  });
  lifecycle = new RunLifecycle({
    store,
    runs: app.locals.runs as RunService,
    grants,
    sandbox:
      deps.sandbox ??
      createSandboxClient(sandboxClientConfig(settings)),
    proxyBaseUrl: settings.proxyPublicUrl,
    socketFactory: deps.socketFactory,
    clock: deps.clock,
    retryMs: deps.retryMs,
    startupMs: deps.startupMs,
    totalMs: deps.totalMs,
  });
  // Interrupted runs are settled and admission stays closed for their slots before anything listens.
  void lifecycle.recover().catch(() => undefined);
  const mgmt = app.listen(settings.mgmtPort, "127.0.0.1");
  const live = isLive ?? ((runId: string) => isLiveRun(store, runId));
  const achlDb = settings.achlEnabled ? openAchlDb(settings.dbPath) : null;
  const proxy = createProxy({ store, grants, isLive: live, fetch, policy: achlPolicy(achlDb) }).listen(settings.proxyPort, settings.proxyHost);
  const servers = [mgmt, proxy];
  const close = async () => {
    lifecycle.dispose();
    await Promise.all(
      servers.map((s) => new Promise<void>((resolve) => {
        s.closeAllConnections();
        s.close(() => resolve());
      })),
    );
    achlDb?.close();
    store.close();
  };
  return { close, servers };
}

// Direct run: both listeners in one process; close them together on shutdown.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const running = startServers(loadSettings());
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, () => void running.close().then(() => process.exit(0)));
  }
  console.log("management and proxy listening");
}
