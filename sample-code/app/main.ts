import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import express, { type NextFunction, type Request, type Response, type Express } from "express";
import { loadSettings, sandboxClientConfig, type Settings } from "./config.js";
import type { DatabaseSync } from "node:sqlite";
import { mountStatic } from "./static.js";
import type { Server } from "node:http";
import { EventHub } from "./events.js";
import { createProxy, GrantStore } from "./proxy.js";
import { wireGrantUsage } from "./achl/budget.js";
import { hasAchlSchema, openAchlDb } from "./achl/db.js";
import { createInternalApi } from "./achl/internal-api.js";
import { seedAchl } from "./achl/fixtures.js";
import { OneShot, type Bridge, type UserRunInput } from "./achl/oneshot.js";
import { seedBaselineReleases } from "./achl/releases.js";
import { achlAdminRouter, applyPersistedEmergency } from "./achl/admin.js";
import { startProjector } from "./achl/projector.js";
import { enforce as enforceRetention } from "./achl/retention.js";
import { startRollout, type Fence } from "./achl/rollout.js";
import { achlRouter, rawUpload } from "./achl/routes.js";
import { achlPolicy } from "./achl/routes-policy.js";
import { errorHandler, providerRouter } from "./providers.js";
import { createCheckerSandbox, type CheckerSandbox } from "./achl/checker.js";
import { createSandboxClient, type SandboxClient } from "./sandbox.js";
import type { SocketFactory } from "./agent.js";
import { isLiveRun, RunLifecycle, RunService, sessionRouter } from "./runs.js";
import { seedEnvModels } from "./env-seed.js";
import { ProviderStore } from "./store.js";

export type { Settings } from "./config.js";

export interface AppOptions {
  startRun?: (sessionId: string) => unknown;
  stopRun?: (sessionId: string) => void;
  heartbeatMs?: number;
  interactionDeadlineMs?: number;
  // React build directory; false disables. Default: <sample-code>/web/dist when it exists.
  staticDir?: string | false;
  // ACHL user API: the learning database and the starter of a verified run. Absent: every /api/achl route answers 503.
  // grants and fence serve the admin emergency switch and safety signals; readOnly (ACHL_ENABLED=0 at boot) leaves GET only.
  achl?: { db: DatabaseSync; start: (input: UserRunInput) => Promise<void>; grants?: GrantStore; fence?: Fence; readOnly?: boolean };
}

export const RETENTION_MS = 60 * 60_000; // retention is by day; hourly is plenty
const SEED_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../achl-seed");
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
  // Raw, 20 MiB: only the ACHL upload. Registered before the JSON parser, which then skips the already-read body.
  app.post("/api/achl/files", rawUpload());
  app.use("/api", parseJson);

  app.use("/api/providers", providerRouter(store, settings));
  app.use("/api/agent/sessions", sessionRouter(runs, store, hub));
  // Admin API first: it has its own paths under /api/achl/admin and must not fall into the user router's 503 gate.
  if (options.achl) {
    app.use("/api/achl/admin", achlAdminRouter({ db: options.achl.db, settings, grants: options.achl.grants, fence: options.achl.fence, readOnly: options.achl.readOnly }));
  }
  app.use("/api/achl", achlRouter({ settings, store, achl: options.achl ?? null }));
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
  checker?: CheckerSandbox;
  bridgeFactory?: () => Bridge;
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
): { close: () => Promise<void>; servers: Server[]; achl: { db: DatabaseSync; oneshot: OneShot } | null } {
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  let lifecycle!: RunLifecycle;
  let oneshot: OneShot | null = null;
  let stopRollout: () => void = () => undefined;
  let stopProjector: () => void = () => undefined;
  let stopRetention: () => void = () => undefined;
  let achlDb: DatabaseSync | null = null;
  const servers: Server[] = [];
  try {
    store.assertEnvNamesFree(settings.envModels?.models.map((m) => m.name) ?? []);
    // ACHL_ENABLED=0 at boot: an existing ACHL database is still opened, so receipts and audit stay readable through the
    // read-only admin router. No writer (seed, rollout, one-shot, learner API) starts.
    const envEnabled = settings.achlEnabled;
    achlDb = envEnabled || hasAchlSchema(settings.dbPath) ? openAchlDb(settings.dbPath) : null;
    // A runtime emergency switch survives a restart: the database is still opened so receipts and audit stay readable.
    if (achlDb) applyPersistedEmergency(achlDb, settings);
    let envSeeded = false; // AGENT_MODELS: with ACHL on, seeded after the catalog (routes, editor role, budget need it); otherwise providers only
    // Every seed runs before anything listens, so a throw here leaves no port bound.
    // A persisted emergency (set from the admin UI before this restart) stops the boot-time writers too: the seeds already
    // exist from the earlier boot that set the switch, and the timers below idle until an approver turns ACHL back on.
    if (achlDb && envEnabled && settings.achlEnabled) {
      seedAchl(achlDb, SEED_ROOT);
      // The configured profile seeds a deployment row only when it is first created; later changes go through casDeployment.
      seedEnvModels(store, achlDb, settings);
      envSeeded = true;
      seedBaselineReleases(achlDb, settings.dataDir, { image: settings.achlImage, thresholdProfile: settings.thresholdProfile });
      achlDb.prepare("UPDATE learning_slot SET holder = NULL, acquired_at = NULL WHERE id = 1").run(); // this process owns the slot: a holder from before a crash is dead
    }
    // Providers-only seed (ACHL off, or a persisted emergency): still before anything listens.
    if (!envSeeded) seedEnvModels(store, null, settings);
    const app = createApp(settings, store, {
      startRun: (id) => lifecycle.startRun(id),
      // Verified runs are driven by the one-shot, not by RunLifecycle.
      stopRun: (id) => (store.getSession(id)?.profile === "achl" && oneshot ? oneshot.stop(id) : lifecycle.stop(id)),
      achl: achlDb
        ? {
            db: achlDb,
            start: (input) => (oneshot ? oneshot.startUserRun(input) : Promise.resolve()),
            grants,
            // Default production fence: revoke the grant, then kill the attempt.
            fence: { revoke: (id) => grants.revoke(id), stop: (id) => { if (oneshot?.isLive(id)) oneshot.stop(id, "killed"); } },
            readOnly: !envEnabled,
          }
        : undefined,
    });
    const sandbox = deps.sandbox ?? createSandboxClient(sandboxClientConfig(settings));
    lifecycle = new RunLifecycle({
      store,
      runs: app.locals.runs as RunService,
      grants,
      sandbox,
      proxyBaseUrl: settings.proxyPublicUrl,
      socketFactory: deps.socketFactory,
      clock: deps.clock,
      retryMs: deps.retryMs,
      startupMs: deps.startupMs,
      totalMs: deps.totalMs,
    });
    // Interrupted runs are settled and admission stays closed for their slots before anything listens.
    void lifecycle.recover().catch(() => undefined);
    servers.push(app.listen(settings.mgmtPort, "127.0.0.1"));
    if (achlDb && envEnabled) {
      const db = achlDb; // a const for the closures below
      const active = (): boolean => settings.achlEnabled;
      stopRollout = startRollout(db, undefined, active);
      stopProjector = startProjector(db, undefined, active); // the 5 s catch-up pass behind commitReceipt's inline projection
      const sweepRetention = (): void => {
        if (!settings.achlEnabled) return; // runtime emergency switch (persisted or set by the admin): no writes
        try {
          enforceRetention(db, Date.now(), settings.dataDir);
        } catch {
          // retried next hour; never throws into the timer
        }
      };
      sweepRetention();
      const retentionTimer = setInterval(sweepRetention, RETENTION_MS);
      retentionTimer.unref();
      stopRetention = () => clearInterval(retentionTimer);
      wireGrantUsage(db, grants); // proxy usage of study grants becomes study spend
      let realChecker: CheckerSandbox | null = null;
      const base = sandboxClientConfig(settings);
      // The checker must not reach the management plane, the proxy or the gateway; built on first use.
      const checker: CheckerSandbox = deps.checker ?? {
        run: (input, signal) =>
          (realChecker ??= createCheckerSandbox({
            domain: settings.openSandboxDomain,
            apiKey: settings.openSandboxApiKey,
            protocol: settings.openSandboxProtocol,
            image: settings.checkerImage,
            networkPolicy: settings.checkerNetworkPolicy ?? true,
            isolation: settings.checkerIsolation ?? true,
            probeTargets: [base.managementHostPort, base.proxyProbeHostPort, ...base.managementProbeExtra],
          })).run(input, signal),
      };
      // Verified runs start the TLS bridge, which only the ACHL image carries (live-verified: the plain agent image has no /opt/achl).
      const achlSandbox = deps.sandbox ?? createSandboxClient({ ...base, image: settings.achlImage });
      oneshot = new OneShot({
        db, store, hub: app.locals.hub as EventHub, grants, sandbox: achlSandbox, checker, settings, bridgeFactory: deps.bridgeFactory,
        clock: deps.clock, startupMs: deps.startupMs, totalMs: deps.totalMs, retryMs: deps.retryMs, retryCleanup: (id) => lifecycle.retryCleanup(id),
      });
    }
    const live = isLive ?? ((runId: string) => isLiveRun(store, runId) || (oneshot?.isLive(runId) ?? false));
    servers.push(createProxy({ store, grants, isLive: live, fetch, policy: achlPolicy(achlDb, settings) }).listen(settings.proxyPort, settings.proxyHost));
    // The learner's API: loopback only, and only when ACHL is on and a learner token is configured.
    if (achlDb && oneshot && settings.learnerToken) {
      servers.push(createInternalApi({ db: achlDb, settings, oneshot, clock: deps.clock }).listen(settings.learnerPort, "127.0.0.1"));
    }
  } catch (e) {
    // Boot failed part-way: release whatever was bound or opened, then surface the original error.
    for (const s of servers) {
      s.closeAllConnections();
      s.close();
    }
    lifecycle?.dispose();
    stopRollout();
    stopProjector();
    stopRetention();
    achlDb?.close();
    store.close();
    throw e;
  }
  const close = async () => {
    lifecycle.dispose();
    await Promise.all(
      servers.map((s) => new Promise<void>((resolve) => {
        s.closeAllConnections();
        s.close(() => resolve());
      })),
    );
    stopRollout();
    stopProjector();
    stopRetention();
    // In-flight verified runs are halted before the database closes: sandboxes are released and no late write hits a closed db.
    await oneshot?.shutdown();
    achlDb?.close();
    store.close();
  };
  return { close, servers, achl: achlDb && oneshot ? { db: achlDb, oneshot } : null };
}

// Direct run: both listeners in one process; close them together on shutdown.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const running = startServers(loadSettings());
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, () => void running.close().then(() => process.exit(0)));
  }
  console.log("management and proxy listening");
}
