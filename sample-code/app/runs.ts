import { Router } from "express";
import { EventHub, streamEvents } from "./events.js";
import { ApiError, type Cleanup, type ProviderStore, type RunStatus } from "./store.js";

const LIVE_STATUSES: ReadonlySet<RunStatus> = new Set(["starting", "running", "waiting"]);

// Proxy admission: a run is live only while its session is non-terminal.
export function isLiveRun(store: ProviderStore, runId: string): boolean {
  const session = store.getSession(runId);
  return session !== undefined && LIVE_STATUSES.has(session.status);
}

export class RunService {
  constructor(
    private readonly store: ProviderStore,
    private readonly hub: EventHub,
    private readonly startRun: (sessionId: string) => unknown,
  ) {}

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
