import { Router } from "express";
import { NotSent, type AgentConnection, type Outcome, type Output } from "./agent.js";
import { EventHub, streamEvents } from "./events.js";
import { ApiError, type Cleanup, type ProviderStore, type RunStatus } from "./store.js";

const LIVE_STATUSES: ReadonlySet<RunStatus> = new Set(["starting", "running", "waiting"]);
const DEFAULT_INTERACTION_DEADLINE_MS = 15 * 60_000;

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

  constructor(
    private readonly store: ProviderStore,
    private readonly hub: EventHub,
    private readonly startRun: (sessionId: string) => unknown,
    private readonly interactionDeadlineMs = DEFAULT_INTERACTION_DEADLINE_MS,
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
    if (typeof body.text === "string" && body.text !== "" && !row.allowFreeText && row.kind !== "question") throw new ApiError(422, "invalid_text");
    const selected = body.selected ?? [];
    if (!Array.isArray(selected) || !selected.every((s): s is string => typeof s === "string")) throw new ApiError(422, "invalid_selected");
    if (!selected.every((s) => row.choices.some((c) => c.id === s))) throw new ApiError(422, "invalid_selected");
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
      this.hub.append(sessionId, out.type, out.data);
      this.refreshStatus(sessionId);
      return;
    }
    this.hub.append(sessionId, out.type, out.data);
  }

  private scheduleExpiry(sessionId: string, requestId: string, delayMs = this.interactionDeadlineMs): void {
    const timer = setTimeout(() => this.expire(sessionId, requestId), delayMs);
    timer.unref();
  }

  private expire(sessionId: string, requestId: string): void {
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

  finish(sessionId: string, input: { outcome: "completed" | "failed" | "cancelled"; cleanup: Cleanup; errorCode: string | null }): number {
    const seq = this.store.finish(sessionId, input);
    this.hub.notify(sessionId);
    return seq;
  }

  confirmCleanup(sessionId: string): void {
    this.store.confirmCleanup(sessionId);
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
