import { Router } from "express";
import { AgentConnection, NotSent, type Outcome, type Output, type SocketFactory } from "./agent.js";
import { EventHub, streamEvents } from "./events.js";
import type { GrantStore } from "./proxy.js";
import { AmbiguousCreateError, type RunSandbox, type SandboxClient } from "./sandbox.js";
import { ApiError, type Cleanup, type CleanupReason, type ProviderStore, type RunStatus, type SessionRecord } from "./store.js";

const LIVE_STATUSES: ReadonlySet<RunStatus> = new Set(["starting", "running", "waiting"]);
const DEFAULT_INTERACTION_DEADLINE_MS = 15 * 60_000;
// An interaction must expire before its run's total deadline, with this much slack.
const DEADLINE_MARGIN_MS = 1000;

// FR-RUN-02 / FR-RUN-03 / Q-1 constants.
export const STARTUP_MS = 90_000;
export const TOTAL_MS = 15 * 60_000;
export const CLEANUP_RETRY_MS = 30_000;
export const AMBIGUOUS_CREATE = "sandbox_create_ambiguous";

// Deny for permission/trust, cancel for question/confirm.
const DENY_DECISION: Record<string, string> = { permission: "deny", trust: "deny", question: "cancel", confirm: "cancel" };

// Proxy admission: a run is live only while its session is non-terminal.
export function isLiveRun(store: ProviderStore, runId: string): boolean {
  const session = store.getSession(runId);
  return session !== undefined && LIVE_STATUSES.has(session.status);
}

export class RunService {
  // Live connections for runs being driven; the interactions route answers through these.
  private readonly connections = new Map<string, AgentConnection>();

  // Pending interaction timers, per session and request. Cleared on resolve and on finish.
  private readonly expiryTimers = new Map<string, Map<string, NodeJS.Timeout>>();

  constructor(
    private readonly store: ProviderStore,
    private readonly hub: EventHub,
    private readonly startRun: (sessionId: string) => unknown,
    private readonly interactionDeadlineMs = DEFAULT_INTERACTION_DEADLINE_MS,
    private readonly stopRun: (sessionId: string) => void = () => undefined,
  ) {}

  // Pumps mapped agent output into storage until the agent reports a terminal result. Cleanup is the caller's job.
  drive(sessionId: string, conn: AgentConnection): Promise<{ outcome: Outcome; errorCode: string | null }> {
    this.connections.set(sessionId, conn);
    return (async () => {
      try {
        this.setStatus(sessionId, "running");
        for await (const out of conn.outputs()) {
          if (out.kind === "terminal") return { outcome: out.outcome, errorCode: out.errorCode };
          this.apply(sessionId, out);
        }
        return { outcome: "failed" as const, errorCode: "agent_disconnected" };
      } catch {
        conn.fail("agent_error");
        return { outcome: "failed" as const, errorCode: "agent_error" };
      } finally {
        this.connections.delete(sessionId);
      }
    })();
  }

  // Forwards a decision exactly once. Validation happens before the claim so a bad body consumes nothing.
  answer(sessionId: string, body: { requestId?: unknown; decision?: unknown; text?: unknown; selected?: unknown }): void {
    const session = this.store.getSession(sessionId);
    if (!session) throw new ApiError(404, "not_found");
    const conn = this.connections.get(sessionId);
    if (session.finishedAt !== null || !(session.status === "waiting" || session.status === "running") || !conn) {
      throw new ApiError(409, "not_live");
    }
    if (typeof body.requestId !== "string" || body.requestId.length === 0) throw new ApiError(422, "invalid_requestId");
    const requestId = body.requestId;
    const row = this.store.getInteraction(sessionId, requestId);
    if (!row || row.status !== "pending") throw new ApiError(409, "stale_request");
    if (typeof body.decision !== "string" || !row.decisions.includes(body.decision)) throw new ApiError(422, "invalid_decision");
    if (body.text !== undefined && body.text !== null && typeof body.text !== "string") throw new ApiError(422, "invalid_text");
    if (typeof body.text === "string" && body.text !== "" && !row.allowFreeText) throw new ApiError(422, "invalid_text");
    const selected = body.selected ?? [];
    if (!Array.isArray(selected) || !selected.every((s): s is string => typeof s === "string")) throw new ApiError(422, "invalid_selected");
    if (!selected.every((s) => row.choices.some((c) => c.id === s))) throw new ApiError(422, "invalid_selected");
    if (new Set(selected).size !== selected.length) throw new ApiError(422, "invalid_selected");
    if (row.kind === "question" && body.decision === "submit" && !selected.length && !body.text?.trim()) {
      throw new ApiError(422, "answer_required");
    }
    if (selected.length > 1 && !row.multiSelect) throw new ApiError(422, "invalid_selected");

    if (!this.store.moveInteraction(sessionId, requestId, "pending", "claimed")) throw new ApiError(409, "duplicate_reply");
    try {
      conn.respond(requestId, body.decision, typeof body.text === "string" ? body.text : undefined, selected);
    } catch (err) {
      if (err instanceof NotSent) {
        // Certainly not written (socket reconnecting): release the claim so the client can retry.
        this.store.moveInteraction(sessionId, requestId, "claimed", "pending");
        throw new ApiError(409, "agent_reconnecting");
      }
      // Delivery is uncertain: never retry the decision. The run fails and enters cleanup.
      conn.fail("agent_error");
      throw new ApiError(502, "delivery_uncertain");
    }
  }

  private apply(sessionId: string, out: Extract<Output, { kind: "event" }>): void {
    if (out.type === "interaction.requested") {
      const d = out.data;
      this.store.insertInteraction(sessionId, String(d.requestId), String(d.kind), d.decisions as string[], (d.choices as unknown[]) ?? [], d.multiSelect === true, d.allowFreeText === true);
      this.hub.append(sessionId, out.type, out.data);
      this.scheduleExpiry(sessionId, String(d.requestId));
      this.refreshStatus(sessionId);
      return;
    }
    if (out.type === "interaction.resolved") {
      // Ignored when the backend already expired or answered this request, so nothing is emitted twice.
      if (!this.store.resolveInteraction(sessionId, String(out.data.requestId))) return;
      this.clearExpiry(sessionId, String(out.data.requestId));
      this.hub.append(sessionId, out.type, out.data);
      this.refreshStatus(sessionId);
      return;
    }
    this.hub.append(sessionId, out.type, out.data);
  }

  // Bounded by the run's persisted deadline, so an interaction never outlives its run.
  private scheduleExpiry(sessionId: string, requestId: string, delayMs = this.interactionDeadlineMs): void {
    const deadline = this.store.getSession(sessionId)?.deadline ?? null;
    const remaining = deadline === null ? delayMs : deadline - Date.now() - DEADLINE_MARGIN_MS;
    this.clearExpiry(sessionId, requestId);
    const timer = setTimeout(() => this.expire(sessionId, requestId), Math.max(0, Math.min(delayMs, remaining)));
    timer.unref();
    let bySession = this.expiryTimers.get(sessionId);
    if (!bySession) {
      bySession = new Map();
      this.expiryTimers.set(sessionId, bySession);
    }
    bySession.set(requestId, timer);
  }

  // requestId omitted: every timer of the session.
  private clearExpiry(sessionId: string, requestId?: string): void {
    const bySession = this.expiryTimers.get(sessionId);
    if (!bySession) return;
    for (const [rid, timer] of bySession) {
      if (requestId === undefined || rid === requestId) {
        clearTimeout(timer);
        bySession.delete(rid);
      }
    }
    if (bySession.size === 0) this.expiryTimers.delete(sessionId);
  }

  private expire(sessionId: string, requestId: string): void {
    this.clearExpiry(sessionId, requestId);
    const session = this.store.getSession(sessionId);
    if (!session || session.finishedAt !== null) return;
    const row = this.store.getInteraction(sessionId, requestId);
    if (!row || !this.store.moveInteraction(sessionId, requestId, "pending", "expired")) return;
    const decision = DENY_DECISION[row.kind] ?? "deny";
    const conn = this.connections.get(sessionId);
    try {
      if (!conn) throw new Error("no live connection");
      conn.respond(requestId, decision);
    } catch (err) {
      if (err instanceof NotSent) {
        // Reconnecting: put the request back and try the deadline again shortly.
        this.store.moveInteraction(sessionId, requestId, "expired", "pending");
        this.scheduleExpiry(sessionId, requestId, Math.min(this.interactionDeadlineMs, 1000));
        return;
      }
      conn?.fail("agent_error");
      return;
    }
    this.hub.append(sessionId, "interaction.resolved", { requestId, kind: row.kind, status: "expired", decision });
    this.refreshStatus(sessionId);
  }

  // Waiting while any request is open, running otherwise.
  private refreshStatus(sessionId: string): void {
    // Once cleanup has started the run no longer goes back to running or waiting.
    if (this.store.getSession(sessionId)?.status === "cleaning") return;
    const next = this.store.hasOpenInteraction(sessionId) ? "waiting" : "running";
    if (this.store.getSession(sessionId)?.status !== next) this.setStatus(sessionId, next);
  }

  reserve(providerId: unknown, message: unknown): string {
    if (typeof providerId !== "string") throw new ApiError(422, "invalid_providerId");
    if (typeof message !== "string" || message.trim().length === 0) throw new ApiError(422, "invalid_message");
    const id = this.store.reserveSession(providerId, message.trim());
    // Fire-and-forget: the run reports its own failures; they never reach the 202 reply.
    void Promise.resolve()
      .then(() => this.startRun(id))
      .catch(() => {
        try {
          this.finish(id, { outcome: "failed", cleanup: "pending", errorCode: "start_failed" });
        } catch {
          // already finished by the run itself
        }
      });
    return id;
  }

  append(sessionId: string, type: string, data: unknown): number {
    return this.hub.append(sessionId, type, data);
  }

  setStatus(sessionId: string, status: "starting" | "running" | "waiting" | "cleaning"): void {
    this.store.setStatus(sessionId, status);
    this.hub.notify(sessionId);
  }

  finish(sessionId: string, input: { outcome: "completed" | "failed" | "cancelled"; cleanup: Cleanup; errorCode: string | null; cleanupReason?: CleanupReason | null }): number {
    const seq = this.store.finish(sessionId, input);
    this.clearExpiry(sessionId);
    this.hub.notify(sessionId);
    return seq;
  }

  confirmCleanup(sessionId: string): void {
    this.store.confirmCleanup(sessionId);
  }

  // Idempotent. 202 while active (abort and cleanup underway), 200 once terminal, 404 when unknown.
  stop(sessionId: string): 202 | 200 {
    const session = this.store.getSession(sessionId);
    if (!session) throw new ApiError(404, "not_found");
    if (session.finishedAt !== null) return 200;
    this.stopRun(sessionId);
    return 202;
  }
}

// undefined/invalid -> null so callers choose between ignoring and rejecting.
function cursorOf(value: unknown): number | null {
  if (typeof value !== "string" || !/^\d+$/.test(value)) return null;
  const n = Number(value);
  return Number.isSafeInteger(n) ? n : null;
}

export function sessionRouter(runs: RunService, store: ProviderStore, hub: EventHub): Router {
  const router = Router();

  router.post("/", (req, res) => {
    const body = (req.body ?? {}) as { providerId?: unknown; message?: unknown };
    res.status(202).json({ id: runs.reserve(body.providerId, body.message) });
  });

  router.post("/:id/stop", (req, res) => {
    res.status(runs.stop(String(req.params.id))).end();
  });

  router.post("/:id/interactions", (req, res) => {
    runs.answer(String(req.params.id), (req.body ?? {}) as Record<string, unknown>);
    res.status(202).end();
  });

  router.get("/", (_req, res) => {
    res.json(
      store.listSessions().map((s) => ({
        id: s.id,
        status: s.status,
        prompt: s.prompt,
        modelLabel: s.modelLabel,
        outcome: s.outcome,
        cleanup: s.cleanup,
        cleanupReason: s.cleanupReason,
        createdAt: s.createdAt,
      })),
    );
  });

  router.get("/:id", (req, res) => {
    const s = store.getSession(String(req.params.id));
    if (!s) throw new ApiError(404, "not_found");
    res.json({
      id: s.id,
      status: s.status,
      prompt: s.prompt,
      modelLabel: s.modelLabel,
      providerId: s.providerId,
      outcome: s.outcome,
      cleanup: s.cleanup,
      cleanupReason: s.cleanupReason,
      errorCode: s.errorCode,
      createdAt: s.createdAt,
      finishedAt: s.finishedAt,
    });
  });

  router.get("/:id/events", (req, res) => {
    const id = String(req.params.id);
    const session = store.getSession(id);
    if (!session) throw new ApiError(404, "not_found");
    const after = cursorOf(req.query.after);
    if (req.query.after !== undefined && after === null) throw new ApiError(422, "invalid_after");
    const from = Math.max(after ?? 0, cursorOf(req.headers["last-event-id"]) ?? 0);
    // Finished and nothing left to send: 204 makes EventSource stop reconnecting.
    if (session.finishedAt !== null && hub.readAfter(id, from, 1).length === 0) {
      res.status(204).end();
      return;
    }
    void streamEvents(res, hub, id, from).catch(() => {
      if (!res.writableEnded) res.destroy();
    });
  });

  return router;
}

export interface RunLifecycleDeps {
  store: ProviderStore;
  runs: RunService;
  grants: GrantStore;
  sandbox: SandboxClient;
  proxyBaseUrl: string;
  socketFactory?: SocketFactory;
  clock?: () => number;
  retryMs?: number;
  startupMs?: number;
  totalMs?: number;
}

interface Halt {
  outcome: Outcome;
  errorCode: string | null;
}

interface RunCtx {
  controller: AbortController;
  halt: Halt | null;
  sandboxId: string | null;
  // Rejects when the run is halted; lets slow SDK calls that cannot be aborted be raced.
  aborted: Promise<never>;
  conn: AgentConnection | null;
  startupTimer: NodeJS.Timeout | null;
  totalTimer: NodeJS.Timeout | null;
}

// Sandbox side of a run: create, provision, connect, prompt, drive, then cleanup on every exit. Also stop and startup recovery.
export class RunLifecycle {
  private readonly active = new Map<string, RunCtx>();
  private readonly stopBeforeStart = new Set<string>();
  private readonly retries = new Map<string, NodeJS.Timeout>();
  private readonly clock: () => number;
  private readonly retryMs: number;
  private readonly startupMs: number;
  private readonly totalMs: number;

  constructor(private readonly deps: RunLifecycleDeps) {
    this.clock = deps.clock ?? Date.now;
    this.retryMs = deps.retryMs ?? CLEANUP_RETRY_MS;
    this.startupMs = deps.startupMs ?? STARTUP_MS;
    this.totalMs = deps.totalMs ?? TOTAL_MS;
  }

  // Runs one session to a terminal state. Never rejects: every exit reaches finalize.
  async startRun(sessionId: string): Promise<void> {
    const controller = new AbortController();
    const aborted = new Promise<never>((_, reject) => controller.signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true }));
    aborted.catch(() => undefined);
    const ctx: RunCtx = { controller, halt: null, sandboxId: null, aborted, conn: null, startupTimer: null, totalTimer: null };
    this.active.set(sessionId, ctx);
    if (this.stopBeforeStart.delete(sessionId)) this.halt(sessionId, ctx, "cancelled", null);
    const deadline = Date.now() + this.totalMs;
    this.deps.store.setDeadline(sessionId, deadline);
    ctx.startupTimer = this.timer(() => this.halt(sessionId, ctx, "failed", "timeout"), this.startupMs);
    ctx.totalTimer = this.timer(() => this.halt(sessionId, ctx, "failed", "timeout"), this.totalMs);
    let result: Halt;
    try {
      result = await this.execute(sessionId, ctx, deadline);
    } catch {
      result = { outcome: "failed", errorCode: "agent_error" };
    }
    await this.finalize(sessionId, ctx, ctx.halt ?? result);
  }

  // Idempotent. Aborts whatever stage is running; the run's own flow performs the cleanup.
  stop(sessionId: string): void {
    const ctx = this.active.get(sessionId);
    if (!ctx) {
      this.stopBeforeStart.add(sessionId);
      return;
    }
    try {
      this.deps.runs.setStatus(sessionId, "cleaning");
    } catch {
      // already finished
    }
    this.halt(sessionId, ctx, "cancelled", null);
  }

  // Startup: runs without a terminal state died with the old process. Settle them as interrupted, then reconcile every pending cleanup.
  // The first part is synchronous, so admission is closed for those slots before the caller starts listening.
  async recover(): Promise<void> {
    const { store, runs } = this.deps;
    for (const s of store.listUnfinished()) {
      if (this.active.has(s.id)) continue;
      try {
        runs.finish(s.id, { outcome: "failed", cleanup: "pending", errorCode: "interrupted" });
      } catch {
        // one session failing must not stop recovery of the rest
      }
    }
    for (const s of store.listCleanupPending()) await this.retryCleanup(s.id).catch(() => false);
  }

  // Reconciles one finished run whose cleanup is pending. Confirms and releases the slot only when settled.
  async retryCleanup(sessionId: string): Promise<boolean> {
    const session = this.deps.store.getSession(sessionId);
    if (!session || session.finishedAt === null) return false;
    if (session.cleanup === "done") return true;
    const reason = await this.attempt(sessionId);
    if (reason === null) {
      this.deps.runs.confirmCleanup(sessionId);
      return true;
    }
    try {
      this.deps.store.setCleanupReason(sessionId, reason);
    } catch {
      // reason is informational only
    }
    this.scheduleRetry(sessionId);
    return false;
  }

  // Cancels scheduled retries and run timers. Does not touch the store.
  dispose(): void {
    for (const t of this.retries.values()) clearTimeout(t);
    this.retries.clear();
    for (const ctx of this.active.values()) this.clearTimers(ctx);
  }

  private async execute(sessionId: string, ctx: RunCtx, deadline: number): Promise<Halt> {
    const { store, runs, grants, sandbox, proxyBaseUrl } = this.deps;
    const session = store.getSession(sessionId);
    if (!session) return { outcome: "failed", errorCode: "not_found" };
    if (ctx.halt) return ctx.halt;

    let provider;
    try {
      provider = store.resolve(session.providerId ?? "");
    } catch {
      return { outcome: "failed", errorCode: "provider_failed" };
    }
    if (ctx.halt) return ctx.halt;

    // Persisted before create: with no sandbox id it marks the create as ambiguous, even after the nominal TTL.
    store.setCreateRequestedAt(sessionId, this.clock());
    let created: { id: string };
    try {
      created = await sandbox.create(sessionId, ctx.controller.signal, { toolNetns: true });
    } catch (err) {
      // Never repeated: when the outcome is unknown the persisted fact keeps the slot waiting for reconciliation.
      if (err instanceof AmbiguousCreateError) return ctx.halt ?? { outcome: "failed", errorCode: AMBIGUOUS_CREATE };
      store.setCreateRequestedAt(sessionId, null); // definitely not created
      return ctx.halt ?? { outcome: "failed", errorCode: "sandbox_create_failed" };
    }
    ctx.sandboxId = created.id;
    store.setSandboxId(sessionId, created.id);
    if (ctx.halt) return ctx.halt;

    // The proxy bearer exists only once the sandbox id is known and is bound to the run's deadline.
    const bearer = grants.issue(sessionId, created.id, provider.id, provider.model, deadline);
    let material: RunSandbox;
    try {
      // Raced against the halt: SDK readiness calls cannot always be aborted, and Stop must not wait for them.
      const provisioning = sandbox.provision(created.id, { proxyBaseUrl, bearer, model: provider.model, signal: ctx.controller.signal });
      provisioning.catch(() => undefined);
      material = await Promise.race([provisioning, ctx.aborted]);
    } catch {
      return ctx.halt ?? { outcome: "failed", errorCode: "sandbox_provision_failed" };
    }
    if (ctx.halt) return ctx.halt;

    const conn = new AgentConnection();
    ctx.conn = conn;
    try {
      await Promise.race([
        conn.connect(material.wssUrl, { ca: material.ca, servername: material.servername }, material.agentToken, { socketFactory: this.deps.socketFactory }),
        ctx.aborted,
      ]);
    } catch {
      return ctx.halt ?? { outcome: "failed", errorCode: "agent_connect_failed" };
    }
    if (ctx.halt) return ctx.halt;
    this.clearStartup(ctx);

    conn.prompt(session.prompt);
    const result = await runs.drive(sessionId, conn);
    return ctx.halt ?? result;
  }

  // Fixes the outcome, revokes access, reconciles and deletes, then writes the terminal state. Pending cleanup keeps the slot.
  private async finalize(sessionId: string, ctx: RunCtx, result: Halt): Promise<void> {
    const { runs, grants } = this.deps;
    this.clearTimers(ctx);
    grants.revoke(sessionId);
    if (ctx.conn) {
      try {
        ctx.conn.abort();
      } catch {
        // socket not open: nothing to tell the agent
      }
      ctx.conn.fail("aborted");
    }
    try {
      runs.setStatus(sessionId, "cleaning");
    } catch {
      // already finished
    }
    const reason = await this.attempt(sessionId);
    try {
      runs.finish(sessionId, {
        outcome: result.outcome,
        cleanup: reason === null ? "done" : "pending",
        errorCode: result.errorCode,
        cleanupReason: reason,
      });
    } catch {
      // already finished
    }
    if (reason !== null) this.scheduleRetry(sessionId);
    this.active.delete(sessionId);
  }

  // The create was sent but no sandbox id was ever stored: the server may still have made one.
  // Absence by label alone does not prove a create request has settled.
  private async attempt(sessionId: string): Promise<CleanupReason | null> {
    const { store, sandbox } = this.deps;
    const session = store.getSession(sessionId);
    if (!session) return null;
    // No create was ever sent and no id is stored: there is nothing to look up, so an unreachable server cannot hold the slot.
    if (session.createRequestedAt === null && session.sandboxId === null) return null;
    let found: string[];
    try {
      found = await sandbox.findByRun(sessionId);
    } catch {
      return "opensandbox_unreachable";
    }
    const targets = new Set<string>([...(session.sandboxId ? [session.sandboxId] : []), ...found]);
    if (!session.sandboxId && !found.length) return "ambiguous_create_wait";
    // Persist the recovered identity before deletion so a crash cannot lose the proof.
    if (!session.sandboxId && found.length === 1) store.setSandboxId(sessionId, found[0]);
    try {
      for (const id of targets) await sandbox.destroy(id);
    } catch {
      return "destroy_unconfirmed";
    }
    // destroy() verifies authoritative absence for each ID. More than one
    // matching ID violates the single-create invariant and needs operator review.
    return !session.sandboxId && found.length !== 1 ? "ambiguous_create_wait" : null;
  }

  private halt(sessionId: string, ctx: RunCtx, outcome: Outcome, errorCode: string | null): void {
    if (ctx.halt) return;
    ctx.halt = { outcome, errorCode };
    // Access ends now, not after provision or cleanup have caught up.
    this.deps.grants.revoke(sessionId);
    ctx.controller.abort();
    if (ctx.conn) {
      try {
        ctx.conn.abort();
      } catch {
        // socket not open: nothing to tell the agent
      }
      ctx.conn.fail(errorCode ?? "aborted");
    }
  }

  private scheduleRetry(sessionId: string): void {
    clearTimeout(this.retries.get(sessionId));
    const timer = setTimeout(() => {
      this.retries.delete(sessionId);
      void this.retryCleanup(sessionId).catch(() => undefined);
    }, this.retryMs);
    timer.unref();
    this.retries.set(sessionId, timer);
  }

  private timer(fn: () => void, ms: number): NodeJS.Timeout {
    const t = setTimeout(fn, ms);
    t.unref();
    return t;
  }

  private clearStartup(ctx: RunCtx): void {
    if (ctx.startupTimer) clearTimeout(ctx.startupTimer);
    ctx.startupTimer = null;
  }

  private clearTimers(ctx: RunCtx): void {
    this.clearStartup(ctx);
    if (ctx.totalTimer) clearTimeout(ctx.totalTimer);
    ctx.totalTimer = null;
  }
}
