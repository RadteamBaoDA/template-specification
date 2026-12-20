import { createHash, randomBytes } from "node:crypto";
import { Readable, Transform } from "node:stream";
import type { ReadableStream as NodeWebStream } from "node:stream/web";
import { pipeline } from "node:stream/promises";
import express, { type Express, type Request, type Response } from "express";
import type { ProviderStore } from "./store.js";

// One short-lived model grant per run. Only the SHA-256 digest of the bearer is kept.
export interface Grant {
  runId: string;
  sandboxId: string;
  providerId: string;
  model: string;
  expiresAt: number;
  revoked: boolean;
  digest: string;
  timer: NodeJS.Timeout;
  controllers: Set<AbortController>;
  purpose: GrantPurpose;
  studyId?: string;
  achl?: { routeRevision: string };
}

export type GrantPurpose = "run" | "eval" | "editor";
export interface Usage {
  input: number;
  output: number;
  known: boolean;
}
export interface IssueOpts {
  purpose?: GrantPurpose;
  studyId?: string;
  achl?: { routeRevision: string };
}
export type PolicyResult = { ok: true } | { ok: false; status: number; code: string };

const MAX_LINE = 1 << 20;

// Side-channel usage scanner: forwards every byte untouched, never throws, never counts a missing usage as zero.
function usageMeter(sse: boolean, done: (u: Usage) => void): Transform {
  let rest = "";
  let overflow = false;
  let found: { input: number; output: number } | undefined;
  let finished = false;
  const scan = (line: string) => {
    let text = line.trim();
    if (sse) {
      if (!text.startsWith("data:")) return;
      text = text.slice(5).trim();
    }
    if (!text.includes('"usage"')) return;
    try {
      const u = (JSON.parse(text) as { usage?: { prompt_tokens?: unknown; completion_tokens?: unknown } | null }).usage;
      const i = u?.prompt_tokens;
      const o = u?.completion_tokens;
      if (typeof i === "number" && typeof o === "number" && Number.isFinite(i) && Number.isFinite(o) && i >= 0 && o >= 0) found = { input: i, output: o };
    } catch {
      // malformed usage stays unknown
    }
  };
  const finish = () => {
    if (finished) return;
    finished = true;
    if (!overflow && rest !== "") scan(rest);
    done(found ? { ...found, known: true } : { input: 0, output: 0, known: false });
  };
  const t = new Transform({
    transform(chunk: Buffer, _enc, cb) {
      cb(null, chunk);
      try {
        rest += chunk.toString("utf8");
        // JSON bodies may be one long line; SSE lines are split on \n.
        if (sse) {
          let nl: number;
          while ((nl = rest.indexOf("\n")) >= 0) {
            if (!overflow) scan(rest.slice(0, nl));
            rest = rest.slice(nl + 1);
            overflow = false;
          }
        }
        if (rest.length > MAX_LINE) {
          rest = "";
          overflow = true;
        }
      } catch {
        // never disturb the stream
      }
    },
    flush(cb) {
      cb();
      finish();
    },
  });
  t.on("close", finish);
  return t;
}

const digest = (value: string): string => createHash("sha256").update(value, "utf8").digest("hex");

export class GrantStore {
  private readonly byDigest = new Map<string, Grant>();
  private readonly byRun = new Map<string, Grant>();
  private readonly totals = new Map<string, Usage & { calls: number }>();
  onUsage?: (g: Grant, u: Usage) => void;

  usage(runId: string): Usage {
    const t = this.totals.get(runId);
    return t ? { input: t.input, output: t.output, known: t.known } : { input: 0, output: 0, known: false };
  }

  record(g: Grant, u: Usage): void {
    const t = this.totals.get(g.runId) ?? { input: 0, output: 0, known: true, calls: 0 };
    t.calls++;
    t.input += u.input;
    t.output += u.output;
    t.known = t.known && u.known;
    this.totals.set(g.runId, t);
    try {
      this.onUsage?.(g, u);
    } catch {
      // a hook failure must not break the stream
    }
  }

  // Returns the bearer once; it is never stored or retrievable afterwards.
  issue(runId: string, sandboxId: string, providerId: string, model: string, expiresAt: number, opts: IssueOpts = {}): string {
    const purpose = opts.purpose ?? "run";
    if (purpose !== "run" && !opts.achl) throw new Error("achl_binding_required");
    this.revoke(runId);
    this.totals.delete(runId);
    const bearer = randomBytes(32).toString("base64url");
    const key = digest(bearer);
    // Expiry revokes: aborts in-flight upstream calls and evicts the grant.
    const timer = setTimeout(() => this.revoke(runId), Math.max(0, expiresAt - Date.now()));
    timer.unref();
    const grant: Grant = { runId, sandboxId, providerId, model, expiresAt, revoked: false, digest: key, timer, controllers: new Set(), purpose, studyId: opts.studyId, achl: opts.achl };
    this.byDigest.set(key, grant);
    this.byRun.set(runId, grant);
    return bearer;
  }

  // Synchronous: access ends now, and in-flight upstream requests for the run are aborted.
  revoke(runId: string): void {
    const grant = this.byRun.get(runId);
    if (!grant) return;
    grant.revoked = true;
    clearTimeout(grant.timer);
    for (const controller of grant.controllers) controller.abort();
    grant.controllers.clear();
    this.byRun.delete(runId);
    this.byDigest.delete(grant.digest);
    // Readers run right after revoke; prune the totals later unless the run id was re-issued meanwhile.
    setTimeout(() => {
      if (!this.byRun.has(runId)) this.totals.delete(runId);
    }, 10 * 60_000).unref();
  }

  // Emergency switch: every outstanding ACHL grant ends now (legacy chat grants are untouched).
  revokeAchl(): void {
    for (const g of [...this.byRun.values()]) if (g.achl) this.revoke(g.runId);
  }

  lookup(bearer: string): Grant | undefined {
    const grant = this.byDigest.get(digest(bearer));
    if (!grant || Date.now() >= grant.expiresAt) return undefined;
    return grant;
  }
}

export interface ProxyDeps {
  store: Pick<ProviderStore, "resolve">;
  grants: GrantStore;
  isLive: (runId: string) => boolean;
  fetch: typeof fetch;
  policy?: (grant: Grant, body: unknown) => PolicyResult;
}

const SAFE_ACCEPT = /text\/event-stream|application\/json/;

function bearerOf(req: Request): string | undefined {
  const auth = req.headers.authorization ?? "";
  return auth.startsWith("Bearer ") ? auth.slice("Bearer ".length) : undefined;
}

// Separate app: only POST /v1/chat/completions. Everything else is a JSON 404.
export function createProxy(deps: ProxyDeps): Express {
  const app = express();
  app.disable("x-powered-by");

  const parseJson = express.json({ limit: "4mb" });

  app.post(
    "/v1/chat/completions",
    (req, res, next) => {
      const token = bearerOf(req);
      const grant = token === undefined ? undefined : deps.grants.lookup(token);
      if (!grant || grant.revoked || !deps.isLive(grant.runId)) {
        res.status(401).json({ error: "unauthorized" });
        return;
      }
      res.locals.grant = grant;
      next();
    },
    parseJson,
    (req, res) => forward(deps, res.locals.grant, req, res),
  );

  app.use((_req, res) => {
    res.status(404).json({ error: "not_found" });
  });
  app.use((err: unknown, _req: Request, res: Response, next: express.NextFunction) => {
    if (res.headersSent) return next();
    const status = (err as { status?: unknown })?.status;
    const client = typeof status === "number" && status >= 400 && status < 500;
    res.status(client ? status : 500).json({ error: client ? "invalid_json" : "internal_error" });
  });
  return app;
}

async function forward(deps: ProxyDeps, grant: Grant, req: Request, res: Response): Promise<void> {
  const fail = (status: number, error: string) => {
    if (!res.headersSent) res.status(status).json({ error });
  };

  const body: unknown = req.body;
  if (typeof body !== "object" || body === null || (body as { model?: unknown }).model !== grant.model) {
    res.status(403).json({ error: "model_not_allowed" });
    return;
  }

  if (deps.policy) {
    const verdict = deps.policy(grant, body);
    if (!verdict.ok) {
      res.status(verdict.status).json({ error: verdict.code });
      return;
    }
  }
  const reqBody = body as Record<string, unknown>;
  if (reqBody.stream === true) {
    const so = typeof reqBody.stream_options === "object" && reqBody.stream_options !== null ? reqBody.stream_options : {};
    reqBody.stream_options = { ...so, include_usage: true };
  }

  let provider;
  try {
    provider = deps.store.resolve(grant.providerId);
  } catch {
    fail(502, "provider_failed");
    return;
  }

  const headers: Record<string, string> = { "content-type": "application/json" };
  const accept = req.headers.accept;
  if (accept !== undefined && SAFE_ACCEPT.test(accept)) headers.accept = accept;
  if (provider.apiKey !== null) headers.authorization = "Bearer " + provider.apiKey;

  // Synchronous from here to fetch(): a revoke cannot slip in between tracking and dispatch.
  if (res.closed || req.socket.destroyed) return;
  if (grant.revoked || Date.now() >= grant.expiresAt || !deps.isLive(grant.runId)) {
    res.status(401).json({ error: "unauthorized" });
    return;
  }
  const controller = new AbortController();
  grant.controllers.add(controller);
  res.on("close", () => {
    if (!res.writableFinished) controller.abort();
  });

  let upstream: globalThis.Response;
  try {
    upstream = await deps.fetch(provider.baseUrl + "/chat/completions", {
      method: "POST",
      headers,
      body: JSON.stringify(body),
      redirect: "error",
      signal: controller.signal,
    });
  } catch {
    grant.controllers.delete(controller);
    deps.grants.record(grant, { input: 0, output: 0, known: false });
    fail(502, "provider_failed");
    return;
  }

  if (!upstream.ok || upstream.body === null) {
    grant.controllers.delete(controller);
    deps.grants.record(grant, { input: 0, output: 0, known: false });
    await upstream.body?.cancel().catch(() => undefined);
    fail(502, "provider_failed");
    return;
  }

  // Headers are committed from here on: a failure can only destroy the response.
  res.status(upstream.status);
  const contentType = upstream.headers.get("content-type");
  if (contentType !== null) res.setHeader("content-type", contentType);
  res.flushHeaders();
  const meter = usageMeter(/text\/event-stream/.test(contentType ?? ""), (u) => deps.grants.record(grant, u));
  try {
    await pipeline(Readable.fromWeb(upstream.body as unknown as NodeWebStream), meter, res);
  } catch {
    if (!res.destroyed) res.destroy();
  } finally {
    grant.controllers.delete(controller);
  }
}
