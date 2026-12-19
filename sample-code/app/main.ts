import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import express, { type NextFunction, type Request, type Response, type Express } from "express";
import { loadSettings, type Settings } from "./config.js";
import { errorHandler, providerRouter } from "./providers.js";
import { ProviderStore } from "./store.js";

export type { Settings } from "./config.js";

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

export function createApp(settings: Settings): Express {
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  const sessions = new Set<string>();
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
  app.use("/api", (_req, res) => {
    res.status(404).json({ error: "not_found" });
  });
  app.use(errorHandler);
  app.locals.store = store;
  return app;
}

// Direct run: loopback-only management listener.
if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const port = Number(process.env.AGENT_MGMT_PORT ?? 3000);
  createApp(loadSettings()).listen(port, "127.0.0.1", () => {
    console.log(`management listening on 127.0.0.1:${port}`);
  });
}
