import { EventEmitter } from "node:events";
import type { Response } from "express";
import type { ProviderStore, StoredEvent } from "./store.js";

const PAGE_SIZE = 200;

// In-process wakeups keyed by session. Storage stays the source of truth.
export class EventHub {
  private readonly emitter = new EventEmitter();

  constructor(
    readonly store: ProviderStore,
    readonly heartbeatMs = 15_000,
  ) {
    this.emitter.setMaxListeners(50);
  }

  // Commit first, then wake readers, so a woken reader always finds the row.
  append(sessionId: string, type: string, data: unknown): number {
    const seq = this.store.appendEvent(sessionId, type, data);
    this.notify(sessionId);
    return seq;
  }

  notify(sessionId: string): void {
    this.emitter.emit(sessionId);
  }

  readAfter(sessionId: string, seq: number, limit = PAGE_SIZE): StoredEvent[] {
    return this.store.readEvents(sessionId, seq, limit);
  }

  listenerCount(sessionId: string): number {
    return this.emitter.listenerCount(sessionId);
  }

  subscribe(sessionId: string, listener: () => void): () => void {
    this.emitter.on(sessionId, listener);
    return () => {
      this.emitter.off(sessionId, listener);
    };
  }
}

// Replays from `from`, then tails. Ends after run.finished. Closing only removes this subscriber.
export async function streamEvents(res: Response, hub: EventHub, sessionId: string, from: number): Promise<void> {
  let closed = false;
  res.on("close", () => {
    closed = true;
  });

  res.status(200);
  res.setHeader("Content-Type", "text/event-stream");
  res.setHeader("Cache-Control", "no-cache");
  res.flushHeaders();

  let cursor = from;
  while (!closed) {
    const page = hub.readAfter(sessionId, cursor);
    if (page.length === 0) {
      if (hub.store.getSession(sessionId)?.finishedAt != null) {
        res.end();
        return;
      }
      await waitForEvents(res, hub, sessionId, cursor);
      continue;
    }
    for (const event of page) {
      if (closed) return;
      cursor = event.seq;
      const flushed = res.write(`id: ${event.seq}\ndata: ${JSON.stringify(event)}\n\n`);
      if (event.type === "run.finished") {
        res.end();
        return;
      }
      if (!flushed) await waitForDrain(res);
    }
  }
}

// Resolves on the next append, heartbeat, or close. Registers before rechecking storage.
function waitForEvents(res: Response, hub: EventHub, sessionId: string, cursor: number): Promise<void> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      res.write(": hb\n\n");
      finish();
    }, hub.heartbeatMs);
    const unsubscribe = hub.subscribe(sessionId, finish);
    res.on("close", finish);

    function finish(): void {
      clearTimeout(timer);
      unsubscribe();
      res.off("close", finish);
      resolve();
    }

    // An append committed between the read above and subscribe() is caught here.
    if (hub.readAfter(sessionId, cursor, 1).length > 0) finish();
  });
}

function waitForDrain(res: Response): Promise<void> {
  return new Promise((resolve) => {
    const done = (): void => {
      res.off("drain", done);
      res.off("close", done);
      resolve();
    };
    res.on("drain", done);
    res.on("close", done);
  });
}
