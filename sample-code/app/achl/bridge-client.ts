import { createHash } from "node:crypto";
import { isIP } from "node:net";
import tls from "node:tls";
import type { RunSandbox } from "../sandbox.js";

export interface AchlMetrics {
  turns: number;
  toolCalls: number;
  invalidCalls: number;
  retries: number;
  repairs: number;
  usageKnown: boolean;
}

export type BridgeEvent =
  | { kind: "agent_event"; promptId: string | null; event: { type: string; [k: string]: unknown } }
  | { kind: "exit"; code: number | null };

type Socket = tls.TLSSocket;
export interface ConnectOpts {
  socketFactory?: (sb: RunSandbox) => Socket;
}

interface Pending {
  id: string | undefined;
  type: string;
  resolve: (data: unknown) => void;
  reject: (e: Error) => void;
}

const MAX_LINE = 8 * 1024 * 1024;
const RECONNECT_TRIES = 5; // consecutive failed attempts per outage
const RECONNECT_TOTAL = 10; // lifetime reconnect budget per client; never reset
const RECONNECT_DELAY_MS = 200;
const AUTH_TIMEOUT_MS = 10_000;
const SNAPSHOT_CAP = 50 * 1024 * 1024 + 256 * 1024; // 50 MiB + one chunk
const MAX_QUEUE = 10_000;
const SNAPSHOT_CODES = new Set(["symlink_refused", "outside_workspace", "special_file_refused", "too_large", "snapshot_failed"]);
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

// Frames carry task content: this class never logs or embeds them in error messages.
export class BridgeClient {
  /** Resume watermark sent as resumeAfter on (re)connect. */
  ackedSeq = 0;
  private seen = 0;
  private sb!: RunSandbox;
  private opts: ConnectOpts = {};
  private sock: Socket | null = null;
  private closed = false;
  private exited = false;
  private reconnectsLeft = RECONNECT_TOTAL;
  private inFlight: string | null = null;
  private pending: Pending[] = [];
  private snap: { chunks: Buffer[]; bytes: number; resolve: (v: { tar: Buffer; sha256: string }) => void; reject: (e: Error) => void } | null = null;
  private queue: Array<BridgeEvent | Error> = [];
  private wake: (() => void) | null = null;

  async connect(sb: RunSandbox, opts: ConnectOpts = {}): Promise<void> {
    this.sb = sb;
    this.opts = opts;
    await this.open();
  }

  /** Resolves only once the bridge has accepted the token (auth_ok frame); TLS connect alone is not "up". */
  private open(): Promise<void> {
    const sb = this.sb;
    return new Promise((resolve, reject) => {
      const u = new URL(sb.wssUrl);
      const sock =
        this.opts.socketFactory?.(sb) ??
        tls.connect({ host: u.hostname, port: Number(u.port), ca: sb.ca, servername: isIP(sb.servername) ? undefined : sb.servername });
      let buf = "";
      let up = false;
      const fail = () => {
        clearTimeout(timer);
        reject(new Error("bridge connect failed"));
      };
      const timer = setTimeout(() => {
        sock.destroy();
        fail();
      }, AUTH_TIMEOUT_MS);
      sock.setEncoding("utf8");
      sock.once("secureConnect", () => {
        sock.write(JSON.stringify({ op: "auth", token: sb.agentToken, resumeAfter: this.ackedSeq }) + "\n");
      });
      sock.on("data", (chunk: string) => {
        buf += chunk;
        if (buf.length > MAX_LINE) return sock.destroy();
        let i: number;
        while ((i = buf.indexOf("\n")) >= 0) {
          const line = buf.slice(0, i);
          buf = buf.slice(i + 1);
          if (!up) {
            if (line === '{"kind":"auth_ok"}') {
              if (this.closed) {
                sock.destroy(); // close() raced the handshake: do not leave an authenticated socket behind
                return fail();
              }
              up = true;
              this.sock = sock; // writable only once authenticated; earlier requests fail fast instead of hanging
              clearTimeout(timer);
              resolve();
              continue;
            }
            return sock.destroy(); // anything before auth_ok is not the protocol
          }
          try {
            this.onLine(line);
          } catch {
            this.fatal(new Error("bridge frame invalid"));
          }
        }
      });
      sock.on("error", () => {
        /* surfaced by close */
      });
      sock.on("close", () => {
        if (this.sock === sock) this.sock = null;
        if (!up) return fail();
        if (!this.closed && !this.exited) void this.reconnect();
      });
    });
  }

  private async reconnect(): Promise<void> {
    this.failPending(new Error("bridge connection lost"));
    for (let n = 0; n < RECONNECT_TRIES && this.reconnectsLeft > 0 && !this.closed; n++) {
      this.reconnectsLeft--;
      await sleep(RECONNECT_DELAY_MS);
      if (this.closed) return;
      try {
        await this.open();
        if (this.closed) this.sock?.destroy();
        return;
      } catch {
        /* retry */
      }
    }
    if (!this.closed) this.fatal(new Error("bridge reconnect failed"));
  }

  /** Terminal: reject everything in flight, emit one error to the event stream, stop reconnecting. */
  private fatal(e: Error) {
    if (this.closed) return;
    this.closed = true;
    this.failPending(e);
    this.queue = [e];
    this.wake?.();
    this.sock?.destroy();
  }

  private failPending(e: Error, snapToo = true) {
    const p = this.pending;
    this.pending = [];
    p.forEach((x) => x.reject(e));
    if (snapToo && this.snap) {
      this.snap.reject(e);
      this.snap = null;
    }
  }

  private push(x: BridgeEvent | Error) {
    if (this.queue.length >= MAX_QUEUE) return this.fatal(new Error("bridge event queue overflow"));
    this.queue.push(x);
    this.wake?.();
  }

  private onLine(line: string) {
    let f: Record<string, unknown>;
    try {
      f = JSON.parse(line);
    } catch {
      return this.push(new Error("bridge frame malformed"));
    }
    if (!f || typeof f !== "object" || Array.isArray(f)) return this.push(new Error("bridge frame malformed"));
    switch (f.kind) {
      case "stdout":
      case "exit": {
        const seq = f.seq as number;
        if (!Number.isSafeInteger(seq) || seq <= this.seen) return; // duplicate after reconnect
        this.seen = seq;
        this.ackedSeq = seq;
        if (f.kind === "exit") {
          this.exited = true;
          this.failPending(new Error("agent exited"), false); // a workspace snapshot does not depend on the child
          return this.push({ kind: "exit", code: (f.code as number | null) ?? null });
        }
        return this.onChildLine(String(f.line));
      }
      case "refused": {
        const i = this.pending.findIndex((p) => p.type === f.type);
        if (i >= 0) return this.pending.splice(i, 1)[0].reject(new Error("bridge refused command"));
        return this.push(new Error("bridge refused command"));
      }
      case "error": {
        const e = new Error(`bridge error: ${String(f.code)}`);
        if (f.code === "replay_gap") return this.fatal(e); // the stream cannot be made contiguous again
        if (f.code === "not_running" && this.pending.length > 0) {
          const a = this.pending.findIndex((p) => p.type === "abort"); // an abort's own not_running must not reject an unrelated rpc
          return this.pending.splice(a >= 0 ? a : 0, 1)[0].reject(e);
        }
        if (this.snap && SNAPSHOT_CODES.has(String(f.code))) {
          this.snap.reject(e);
          this.snap = null;
          return;
        }
        return this.push(e);
      }
      case "snapshot_chunk": {
        const s = this.snap;
        if (!s) return;
        const bad = (m: string) => {
          this.snap = null;
          s.reject(new Error(m));
        };
        if (f.index !== s.chunks.length || typeof f.data !== "string") return bad("snapshot chunk out of order");
        const b = Buffer.from(f.data, "base64");
        if (s.bytes + b.length > SNAPSHOT_CAP) return bad("snapshot too large");
        s.bytes += b.length;
        s.chunks.push(b);
        return;
      }
      case "snapshot_end": {
        const s = this.snap;
        if (!s) return;
        this.snap = null;
        const tar = Buffer.concat(s.chunks);
        const sha256 = createHash("sha256").update(tar).digest("hex");
        if (sha256 !== f.sha256 || tar.length !== f.bytes) return s.reject(new Error("snapshot integrity check failed"));
        return s.resolve({ tar, sha256 });
      }
    }
  }

  private onChildLine(line: string) {
    let m: Record<string, unknown>;
    try {
      m = JSON.parse(line);
    } catch {
      return; // non-JSON child output is not part of the protocol
    }
    if (!m || typeof m !== "object") return;
    if (m.type === "response") {
      const i = this.pending.findIndex((p) => (m.id !== undefined ? p.id === m.id : p.type === m.command));
      if (i < 0) return;
      const p = this.pending.splice(i, 1)[0];
      return m.success === true ? p.resolve(m.data) : p.reject(new Error("agent command failed"));
    }
    if (m.type === "event" && m.event && typeof m.event === "object") {
      const event = m.event as { type: string };
      const pid = typeof m.promptId === "string" ? m.promptId : this.inFlight;
      if (typeof m.promptId === "string" && event.type === "agent_end" && this.inFlight === m.promptId) this.inFlight = null;
      this.push({ kind: "agent_event", promptId: pid, event });
    }
  }

  private write(o: object) {
    if (!this.sock) throw new Error("bridge not connected");
    this.sock.write(JSON.stringify(o) + "\n");
  }

  async launch(mode: "achl" | "editor", leaseExpiresAt: number): Promise<void> {
    this.write({ op: "launch", mode, leaseExpiresAt });
  }

  /** Sends an allowed RPC command and resolves with the response data once the agent answers. */
  rpc(command: { type: string; id?: string; [k: string]: unknown }): Promise<unknown> {
    return new Promise((resolve, reject) => {
      this.pending.push({ id: command.id, type: command.type, resolve, reject });
      try {
        this.write({ op: "rpc", command });
      } catch (e) {
        this.pending.pop();
        reject(e);
      }
    });
  }

  async prompt(id: string, message: string): Promise<void> {
    this.inFlight = id;
    try {
      await this.rpc({ type: "prompt", id, message });
    } catch (e) {
      this.inFlight = null;
      throw e;
    }
  }

  private n = 0;
  async getState(): Promise<{ achlMetrics?: AchlMetrics; usage: { input: number; output: number } }> {
    const d = (await this.rpc({ type: "get_state", id: `gs-${++this.n}` })) as {
      achlMetrics?: AchlMetrics;
      usage?: { input?: number; output?: number };
    };
    return { achlMetrics: d?.achlMetrics, usage: { input: d?.usage?.input ?? 0, output: d?.usage?.output ?? 0 } };
  }

  abort(): void {
    this.pending.push({ id: undefined, type: "abort", resolve: () => {}, reject: () => {} });
    try {
      this.write({ op: "rpc", command: { type: "abort" } });
    } catch {
      this.pending.pop(); // not connected: nothing to abort
    }
  }

  kill(): void {
    try {
      this.write({ op: "kill" });
    } catch {
      /* not connected */
    }
  }

  snapshot(dir: string): Promise<{ tar: Buffer; sha256: string }> {
    if (this.snap) return Promise.reject(new Error("snapshot already in progress"));
    return new Promise((resolve, reject) => {
      this.snap = { chunks: [], bytes: 0, resolve, reject };
      try {
        this.write({ op: "snapshot", dir });
      } catch (e) {
        this.snap = null;
        reject(e);
      }
    });
  }

  async *events(): AsyncGenerator<BridgeEvent> {
    for (;;) {
      const x = this.queue.shift();
      if (x === undefined) {
        if (this.closed) return;
        await new Promise<void>((r) => (this.wake = r));
        this.wake = null;
        continue;
      }
      if (x instanceof Error) throw x;
      yield x;
      if (x.kind === "exit") return;
    }
  }

  close(): void {
    this.closed = true;
    this.sock?.destroy();
    this.wake?.();
  }
}
