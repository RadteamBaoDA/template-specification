import type { DatabaseSync } from "node:sqlite";
import { nowMs } from "./db.js";

// The learning slot: one eval or editor run at a time, independent of the user run slot (user runs never wait here).
export const SLOT_LEASE_MS = 30 * 60_000; // longer than one run (15 min) plus its cleanup retries

/** Takes the single slot row for `holder`. A holder that is older than `leaseMs` is taken over. */
export function acquire(db: DatabaseSync, holder: string, leaseMs: number): boolean {
  const now = nowMs();
  db.prepare("INSERT OR IGNORE INTO learning_slot(id, holder, acquired_at) VALUES (1, NULL, NULL)").run();
  const r = db
    .prepare("UPDATE learning_slot SET holder = ?, acquired_at = ? WHERE id = 1 AND (holder IS NULL OR holder = ? OR acquired_at IS NULL OR acquired_at + ? <= ?)")
    .run(holder, now, holder, leaseMs, now);
  return Number(r.changes) === 1;
}

/** Frees the slot only if `holder` still owns it. */
export function release(db: DatabaseSync, holder: string): void {
  db.prepare("UPDATE learning_slot SET holder = NULL, acquired_at = NULL WHERE id = 1 AND holder = ?").run(holder);
}

const GLOBAL: object = {};
const chains = new WeakMap<object, Promise<unknown>>();

/** Runs fn after every earlier queued fn finished (FIFO, one at a time). `key` scopes the queue (default: process-wide). */
export function queue<T>(fn: () => Promise<T>, key: object = GLOBAL): Promise<T> {
  const run = (chains.get(key) ?? Promise.resolve()).then(fn);
  chains.set(key, run.then(() => undefined, () => undefined));
  return run;
}

const cancelers = new Set<() => void>();

/** Registers a function that stops whatever the slot holder is running (the emergency switch calls cancelHolder). */
export function onCancel(fn: () => void): () => void {
  cancelers.add(fn);
  return () => void cancelers.delete(fn);
}

/** Emergency switch: stop the running holder and, when `db` is given, free the slot row at once. */
export function cancelHolder(db?: DatabaseSync): void {
  for (const c of cancelers) {
    try {
      c();
    } catch {
      // one failing canceler must not keep the others from running
    }
  }
  db?.prepare("UPDATE learning_slot SET holder = NULL, acquired_at = NULL WHERE id = 1").run();
}
