import { isIP } from "node:net";
import { EventEmitter } from "node:events";
import WebSocket from "ws";

export type Outcome = "completed" | "failed" | "cancelled";
export type Output =
  | { kind: "event"; type: string; data: Record<string, unknown> }
  | { kind: "terminal"; outcome: Outcome; errorCode: string | null };

export interface Trust {
  ca: string | Buffer;
  servername?: string;
}

// The subset of ws.WebSocket this module uses. Tests inject a scripted fake.
export interface AgentSocket extends EventEmitter {
  send(data: string, cb?: (err?: Error) => void): void;
  close(): void;
  terminate(): void;
}

// The socket is not open, so the frame was certainly not written. Safe for the caller to retry later.
export class NotSent extends Error {
  constructor() {
    super("agent socket not open");
  }
}

export interface SocketOptions {
  ca: string | Buffer;
  servername?: string;
  rejectUnauthorized: true;
  headers: Record<string, string>;
}

export type SocketFactory = (url: string, options: SocketOptions) => AgentSocket;

// Untrusted agent frames: fields are checked where they are used.
type Frame = Record<string, any>;

const MAX_RECONNECTS = 3;
const SUMMARY_MAX = 200;
const INTERACTION_SUMMARY_MAX = 500;
const HANDSHAKE_TIMEOUT_MS = 10_000;
const LIVENESS_MS = 75_000;
const BACKOFF_MS = 500;
const defaultFactory: SocketFactory = (url, options) =>
  new WebSocket(url, { ...options, handshakeTimeout: HANDSHAKE_TIMEOUT_MS }) as unknown as AgentSocket;

function clean(text: string, max = SUMMARY_MAX): string {
  const flat = text.replace(/[\x00-\x1f\x7f]/g, " ");
  return flat.length > max ? flat.slice(0, max - 1) + "…" : flat;
}

// Tool name plus one allowlisted argument. Raw args and results never enter a summary.
const SUMMARY_ARG: Record<string, string> = {
  bash: "command",
  powershell: "command",
  read: "path",
  write: "path",
  edit: "path",
  delegate_agent: "agent",
};

function preview(name: string, args: unknown): string {
  const key = SUMMARY_ARG[name];
  const value = key !== undefined && args !== null && typeof args === "object" ? (args as Frame)[key] : undefined;
  return clean(typeof value === "string" && value !== "" ? `${name}: ${value}` : name);
}

const event = (type: string, data: Record<string, unknown>): Output => ({ kind: "event", type, data });
const terminal = (outcome: Outcome, errorCode: string | null): Output => ({ kind: "terminal", outcome, errorCode });
const tool = (type: string, toolCallId: string, name: string, summary: string, extra: Record<string, unknown> = {}): Output =>
  event(type, { toolCallId, name: clean(name), summary, ...extra });

// Maps Rust frames to public events. Agent seq is handled by the connection, not here.
// Never put arbitrary file bodies, stdout or environment values into the replay log.
// Only public, structured measurements and recognizable test summaries are exposed.
function toolMetrics(name: string, result?: Frame) {
  const blocks = Array.isArray(result?.content) ? result.content : [];
  const text = blocks.filter((b: Frame) => b?.type === "text" && typeof b.text === "string")
    .map((b: Frame) => b.text).join("");
  const exitCode = result?.details?.exitCode;
  const total = result?.details?.bytes;
  const outputBytes = Number.isSafeInteger(total) && total >= 0 ? total : Buffer.byteLength(text);
  const matches = name === "bash" || name === "powershell"
    ? text.match(/\b\d{1,8} (?:tests? )?(?:passed|failed|skipped)\b/gi) : null;
  return {
    ...(text || outputBytes ? { outputBytes } : {}),
    ...(Number.isSafeInteger(exitCode) ? {exitCode} : {}),
    ...(matches ? {preview: matches.slice(-4).join(", ")} : {}),
    ...(result?.details?.truncated === true ? {truncated:true} : {}),
  };
}

class Mapper {
  private messageCount = 0;
  private messageId = "";
  private stopReason: string | null = null;
  private input: number | null = null;
  private output: number | null = null;
  private readonly previews = new Map<string, string>();
  private readonly kinds = new Map<string, string>();
  private readonly updated = new Map<string, string>();

  mapEvent(ev: Frame): Output[] {
    // Project only known labels and counters. Never forward raw model context or lesson text.
    const count = (n: unknown) => typeof n === "number" && Number.isSafeInteger(n) && n >= 0 ? n : null;
    switch (ev.type) {
      case "adaptive_progress":
        if (!["professional","legal","office","web","code","general"].includes(ev.family)
          || typeof ev.stage !== "string"
          || !/^(analyzing|selected|assigned|checking|semantic_check|response_format_passed|repair|artifact_repair|change_strategy|repeated_failure|incomplete|milestone_\d{1,2})$/.test(ev.stage)) return [];
        return [event("adaptive.progress", { family: ev.family, stage: ev.stage, compact: ev.compact === true, lesson: ev.lesson === true })];
      case "adaptive_selection":
        return [event("adaptive.selection", { active: count(ev.active), deferred: count(ev.deferred) })];
      case "adaptive_metrics":
        return [event("adaptive.metrics", {
          requests: count(ev.requests), calls: count(ev.toolCalls), errors: count(ev.toolErrors),
          repairs: count(ev.repairs), checks: count(ev.checks),
          ...(ev.semantic && {
            verificationCalls: count(ev.semantic.verificationCalls),
            semanticVerified: typeof ev.semantic.semanticVerified === "boolean" ? ev.semantic.semanticVerified : null,
          }),
        })];
      case "message_start":
        if (ev.message?.role === "assistant") this.messageId = `m${++this.messageCount}`;
        return [];
      case "message_update": {
        const u = ev.assistantMessageEvent;
        if (u?.type !== "text_delta") return [];
        return [event("message.delta", { messageId: this.messageId, contentIndex: u.contentIndex, delta: String(u.delta ?? "") })];
      }
      case "message_end":
        return ev.message?.role === "assistant" ? this.assistantEnd(ev.message) : [];
      case "tool_execution_start": {
        const summary = preview(ev.toolName, ev.args);
        this.previews.set(ev.toolCallId, summary);
        const out = [tool("tool.started", ev.toolCallId, ev.toolName, summary)];
        if (ev.toolName === "delegate_agent") out.push(event("subagent.updated", { id: ev.toolCallId, status: "running", summary }));
        return out;
      }
      case "tool_execution_update": {
        const metrics = toolMetrics(ev.toolName, ev.partialResult);
        const snapshot = JSON.stringify(metrics);
        if (this.updated.get(ev.toolCallId) === snapshot) return [];
        this.updated.set(ev.toolCallId, snapshot);
        const summary = this.previews.get(ev.toolCallId) ?? preview(ev.toolName, ev.args);
        return [tool("tool.updated", ev.toolCallId, ev.toolName, summary, metrics)];
      }
      case "tool_execution_end":
        return this.toolEnd(ev);
      case "turn_error":
        // Adaptive validation may report a failed turn before the withheld agent_end.
        if (this.stopReason === "length") return [terminal("failed", "output_truncated")];
        if (String(ev.error).startsWith("incomplete:")) return [terminal("failed", "output_incomplete")];
        return [terminal("failed", String(ev.error).startsWith("budget_exhausted:") ? "budget_exhausted" : "agent_error")];
      case "agent_end": {
        const last = Array.isArray(ev.messages) ? ev.messages.findLast((m: Frame) => m?.role === "assistant") : undefined;
        const reason = this.stopReason ?? last?.stopReason;
        if (reason === "aborted") return [terminal("cancelled", null)];
        if (reason === "length") return [terminal("failed", "output_truncated")];
        if (reason === "error") return [terminal("failed", "provider_failed")];
        if (reason === "toolUse") return [terminal("failed", "unfinished_tool_turn")];
        if (reason !== "stop") return [terminal("failed", "missing_final_answer")];
        return [terminal("completed", null)];
      }
      default:
        return [];
    }
  }

  mapInteraction(frame: Frame): Output[] {
    if (frame.type === "interaction_resolved") {
      const kind = this.kinds.get(frame.requestId) ?? "unknown";
      const data: Record<string, unknown> = { requestId: frame.requestId, kind, status: frame.status };
      if (typeof frame.decision === "string") data.decision = frame.decision;
      return [event("interaction.resolved", data)];
    }
    const r: Frame = frame.request ?? {};
    this.kinds.set(String(r.requestId), String(r.kind));
    const options: Frame[] = Array.isArray(r.options) ? r.options : [];
    const ids = options.map((o) => String(o.id));
    const decisions =
      r.kind === "question" ? ["submit", "cancel"] : ids.length > 0 ? ids : r.kind === "confirm" ? ["confirm", "cancel"] : ["allow_once", "deny"];
    const data: Record<string, unknown> = {
      requestId: String(r.requestId),
      kind: String(r.kind),
      summary: clean(r.description ? `${r.title ?? r.kind}: ${r.description}` : String(r.title ?? r.kind), INTERACTION_SUMMARY_MAX),
      decisions,
      multiSelect: r.multiSelect === true,
      allowFreeText: r.allowFreeText === true,
    };
    if (r.kind === "question" || r.kind === "confirm") {
      data.choices = options.map((o) => ({ id: String(o.id), label: clean(String(o.label ?? o.id)) }));
    }
    return [event("interaction.requested", data)];
  }

  private assistantEnd(msg: Frame): Output[] {
    const out: Output[] = [];
    const content: Frame[] = Array.isArray(msg.content) ? msg.content : [];
    content.forEach((block, index) => {
      if (block?.type === "text") {
        out.push(event("message.completed", { messageId: this.messageId, contentIndex: index, text: String(block.text ?? "") }));
      }
    });
    // Usage is per assistant message; missing usage adds nothing, so totals stay null until seen.
    if (typeof msg.usage?.input === "number") this.input = (this.input ?? 0) + msg.usage.input;
    if (typeof msg.usage?.output === "number") this.output = (this.output ?? 0) + msg.usage.output;
    out.push(event("usage.updated", { inputTokens: this.input, outputTokens: this.output }));
    this.stopReason = typeof msg.stopReason === "string" ? msg.stopReason : null;
    if (this.stopReason === "error") out.push(terminal("failed", "provider_failed"));
    return out;
  }

  private toolEnd(ev: Frame): Output[] {
    const isError = ev.isError === true;
    const summary = this.previews.get(ev.toolCallId) ?? preview(ev.toolName, undefined);
    const out = [tool("tool.finished", ev.toolCallId, ev.toolName, summary, {
      isError, ...toolMetrics(ev.toolName, ev.result),
      ...(Number.isFinite(ev.durationMs) ? {durationMs:ev.durationMs} : {}),
    })];
    const details: Frame = ev.result?.details ?? {};
    if (!isError && ev.toolName === "update_plan" && Array.isArray(details.items)) {
      const items: Frame[] = details.items;
      const states = items.map((i) => i?.state);
      const done = states.filter((s) => s === "done" || s === "skipped").length;
      const status = states.includes("blocked")
        ? "blocked"
        : states.includes("active")
          ? "active"
          : items.length > 0 && done === items.length
            ? "done"
            : "pending";
      const planSummary = typeof details.summary === "string" ? clean(details.summary) : `${done}/${items.length} done`;
      out.push(event("plan.updated", { id: "plan", status, summary: planSummary }));
    }
    if (ev.toolName === "delegate_agent") {
      const status = isError ? "failed" : details.budgetExhausted === true ? "budget_exhausted" : "completed";
      const agent = typeof details.agent === "string" ? details.agent : "subagent";
      const turns = typeof details.turns === "number" ? details.turns : 0;
      out.push(event("subagent.updated", { id: ev.toolCallId, status, summary: clean(`${agent}, ${turns} turns`) }));
    }
    return out;
  }
}

// One agent run over WSS. Owns resume, duplicate suppression and the public output queue.
export class AgentConnection {
  private socket: AgentSocket | null = null;
  private open = false;
  private finished = false;
  private endpoint = "";
  private trust: Trust = { ca: "" };
  private token = "";
  private factory: SocketFactory = defaultFactory;
  private resumeToken: string | null = null;
  private lastAgentSeq = 0;
  private promptSent = false;
  private aborted = false;
  private livenessMs = LIVENESS_MS;
  private backoffMs = BACKOFF_MS;
  private liveness: NodeJS.Timeout | null = null;
  // Commands written but not yet answered; suspect = those open when a socket dropped.
  private readonly unacked = new Set<string>();
  private readonly suspect = new Set<string>();
  private replayTarget: number | null = null;
  private readonly mapper = new Mapper();
  private readonly queue: Output[] = [];
  private wake: (() => void) | null = null;

  async connect(endpoint: string, trust: Trust, token: string, opts: { socketFactory?: SocketFactory; livenessMs?: number; backoffMs?: number } = {}): Promise<void> {
    this.livenessMs = opts.livenessMs ?? LIVENESS_MS;
    this.backoffMs = opts.backoffMs ?? BACKOFF_MS;
    this.endpoint = endpoint;
    this.trust = trust;
    this.token = token;
    this.factory = opts.socketFactory ?? defaultFactory;
    this.adopt(await this.dial());
    this.write({ type: "set_event_mode", id: "mode", mode: "delta" });
  }

  // Exactly once per run: a reconnect resumes the stream and never resends the prompt.
  prompt(message: string): void {
    if (this.promptSent) throw new Error("prompt already sent");
    this.promptSent = true;
    this.write({ type: "prompt", id: "prompt", message }, true);
  }

  respond(requestId: string, decision: string, text?: string, selected?: string[]): void {
    this.write(
      {
        type: "interaction_response",
        id: `resp-${requestId}`,
        requestId,
        decision,
        selected: selected ?? [],
        text: text ?? null,
        remember: false,
      },
      true,
    );
  }

  abort(): void {
    this.aborted = true;
    this.write({ type: "abort", id: "abort" });
  }

  // Ends the run from outside (e.g. a reply whose delivery is uncertain). Emits one terminal output.
  fail(errorCode: string): void {
    this.end("failed", errorCode);
  }

  async *outputs(): AsyncGenerator<Output> {
    for (;;) {
      while (this.queue.length === 0) await new Promise<void>((resolve) => (this.wake = resolve));
      const next = this.queue.shift()!;
      yield next;
      if (next.kind === "terminal") return;
    }
  }

  // tracked commands are expected to be answered by a `response` frame with the same id.
  private write(frame: object, tracked = false): void {
    if (this.socket === null || !this.open) throw new NotSent();
    const id = (frame as { id?: string }).id;
    if (tracked && id !== undefined) this.unacked.add(id);
    // A failed send callback means the frame may or may not have left: fail, never resend.
    this.socket.send(JSON.stringify(frame), (err) => {
      if (err) this.end("failed", "agent_error");
    });
  }

  private touch(): void {
    if (this.liveness) clearTimeout(this.liveness);
    const socket = this.socket;
    this.liveness = setTimeout(() => socket?.terminate(), this.livenessMs);
    this.liveness.unref();
  }

  private dial(): Promise<AgentSocket> {
    const socket = this.factory(this.endpoint, {
      ca: this.trust.ca,
      servername: this.trust.servername && !isIP(this.trust.servername) ? this.trust.servername : undefined,
      rejectUnauthorized: true,
      headers: { authorization: `Bearer ${this.token}` },
    });
    return new Promise((resolve, reject) => {
      socket.once("open", () => resolve(socket));
      socket.once("error", () => reject(new Error("agent_connect_failed")));
      socket.once("close", () => reject(new Error("agent_connect_failed")));
    });
  }

  private adopt(socket: AgentSocket): void {
    this.socket = socket;
    this.open = true;
    socket.on("error", () => undefined);
    socket.on("message", (data: unknown) => {
      this.touch();
      this.onRaw(String(data));
    });
    socket.on("ping", () => this.touch());
    socket.on("close", () => this.onClose(socket));
    this.touch();
  }

  private onClose(socket: AgentSocket): void {
    if (socket !== this.socket) return;
    this.socket = null;
    this.open = false;
    if (this.liveness) clearTimeout(this.liveness);
    for (const id of this.unacked) this.suspect.add(id);
    if (!this.finished) void this.reconnect();
  }

  // Resume is the first frame on the new socket; afterSeq is the last agent seq applied.
  private async reconnect(): Promise<void> {
    if (this.resumeToken === null) return this.end("failed", "agent_disconnected");
    for (let attempt = 0; attempt < MAX_RECONNECTS && !this.finished; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, this.backoffMs * 2 ** attempt));
      if (this.finished) return;
      let socket: AgentSocket;
      try {
        socket = await this.dial();
      } catch {
        continue;
      }
      if (this.finished) {
        socket.close();
        return;
      }
      this.adopt(socket);
      this.write({ type: "resume", id: "resume", resumeToken: this.resumeToken, afterSeq: this.lastAgentSeq });
      return;
    }
    this.end("failed", "agent_disconnected");
  }

  private onRaw(raw: string): void {
    if (this.finished) return;
    let frame: Frame;
    try {
      frame = JSON.parse(raw) as Frame;
    } catch {
      return;
    }
    try {
      if (typeof frame.seq === "number") {
        if (frame.seq <= this.lastAgentSeq) return;
        this.lastAgentSeq = frame.seq;
      }
      if (frame.type === "response") this.onResponse(frame);
      else if (frame.type === "event") this.onEvent(frame.event as Frame);
      else if (frame.type === "interaction_request" || frame.type === "interaction_resolved") this.emitAll(this.mapper.mapInteraction(frame));
      this.checkCaughtUp();
    } catch {
      this.end("failed", "agent_error");
    }
  }

  private onResponse(frame: Frame): void {
    if (frame.command === "resume") {
      if (frame.success !== true) return this.end("failed", "agent_replay_gap");
      this.write({ type: "set_event_mode", id: "mode", mode: "delta" });
      this.replayTarget = typeof frame.data?.seq === "number" ? frame.data.seq : this.lastAgentSeq;
      this.checkCaughtUp();
      return;
    }
    if (typeof frame.id === "string") this.unacked.delete(frame.id);
    if (frame.command === "interaction_response" && frame.success !== true && typeof frame.id === "string" && frame.id.startsWith("resp-")) {
      // The agent never saw this answer: release the request instead of waiting forever.
      const requestId = frame.id.slice("resp-".length);
      return this.emitAll(this.mapper.mapInteraction({ type: "interaction_resolved", requestId, status: "failed" }));
    }
    if (frame.command === "prompt" && frame.success !== true) return this.end("failed", "prompt_rejected");
    if (frame.command === "parse") return this.end("failed", "agent_error");
  }

  private onEvent(ev: Frame): void {
    if (ev.type === "session_started") {
      if (typeof ev.resumeToken === "string") this.resumeToken = ev.resumeToken;
      return;
    }
    if (ev.type === "agent_end" && this.aborted) return this.end("cancelled", null);
    this.emitAll(this.mapper.mapEvent(ev));
  }

  // Once replay has reached the resume reply's seq, a command still unanswered was never processed.
  private checkCaughtUp(): void {
    if (this.replayTarget === null || this.lastAgentSeq < this.replayTarget) return;
    this.replayTarget = null;
    const lost = [...this.suspect].some((id) => this.unacked.has(id));
    this.suspect.clear();
    if (lost) this.end("failed", "agent_error");
  }

  private emitAll(outs: Output[]): void {
    for (const o of outs) {
      if (this.finished) return;
      if (o.kind === "terminal") this.end(o.outcome === "completed" && this.aborted ? "cancelled" : o.outcome, o.errorCode);
      else this.push(o);
    }
  }

  private end(outcome: Outcome, errorCode: string | null): void {
    if (this.finished) return;
    this.finished = true;
    if (this.liveness) clearTimeout(this.liveness);
    this.push(terminal(outcome, errorCode));
    this.socket?.close();
  }

  private push(o: Output): void {
    this.queue.push(o);
    const wake = this.wake;
    this.wake = null;
    wake?.();
  }
}
