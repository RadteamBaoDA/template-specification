// TEST DOUBLE: replaces the OpenSandbox sandbox and the Rust agent transport in the default E2E mode.
// It emits frames in the rust-lightweight-agent wss-serve shape (see .superpowers/sdd/2026-12-19-agent-sample/rust-wss-protocol.md).
// It is not the agent and proves nothing about model or tool quality. Runtime label: "test-double sandbox+agent".
import { EventEmitter } from "node:events";
import type { AgentSocket, SocketFactory, SocketOptions } from "../app/agent.js";
import type { ProvisionOptions, RunSandbox, SandboxClient } from "../app/sandbox.js";

export const TEST_DOUBLE_LABEL = "test-double sandbox+agent";

type Frame = Record<string, any>;

// Chosen from the prompt text so specs can ask for each behaviour.
export function scenarioFor(message: string): "slow-finish" | "slow" | "html" | "normal" {
  if (message.includes("slow-finish")) return "slow-finish";
  if (message.includes("slow")) return "slow";
  if (message.includes("<b>x</b>")) return "html";
  return "normal";
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

class ScriptedAgentSocket extends EventEmitter implements AgentSocket {
  private seq = 0;
  private aborted = false;
  private turn: Promise<void> | null = null;
  private readonly waiters = new Map<string, (decision: string) => void>();

  constructor(readonly url: string, readonly options: SocketOptions) {
    super();
    setImmediate(() => {
      this.emit("open");
      // Listeners attach after 'open' resolves; the first frame is session_started.
      setTimeout(() => this.emitFrame({ type: "event", event: { type: "session_started", resumeToken: "0".repeat(32) } }), 0);
    });
  }

  send(data: string, cb?: (err?: Error) => void): void {
    cb?.();
    const frame = JSON.parse(data) as Frame;
    setTimeout(() => this.handle(frame), 0);
  }

  close(): void {
    this.emit("close");
  }

  terminate(): void {
    this.close();
  }

  private emitFrame(body: Frame): void {
    this.seq += 1;
    this.emit("message", JSON.stringify({ seq: this.seq, ...body }));
  }

  private respond(command: string, id: unknown, success: boolean, data?: unknown, error?: string): void {
    this.emitFrame({ type: "response", command, id, success, ...(data !== undefined ? { data } : {}), ...(error ? { error } : {}) });
  }

  private event(type: string, fields: Frame = {}): void {
    this.emitFrame({ type: "event", event: { type, ...fields } });
  }

  private handle(frame: Frame): void {
    switch (frame.type) {
      case "set_event_mode":
        this.respond("set_event_mode", frame.id, true, { mode: "delta" });
        return;
      case "prompt":
        this.respond("prompt", frame.id, true, { disposition: "started" });
        this.turn = this.runTurn(String(frame.message ?? ""));
        return;
      case "interaction_response": {
        const waiter = this.waiters.get(String(frame.requestId));
        if (!waiter) {
          this.respond("interaction_response", frame.id, false, undefined, `No pending interaction found with requestId "${frame.requestId}"`);
          return;
        }
        this.waiters.delete(String(frame.requestId));
        this.respond("interaction_response", frame.id, true, { requestId: frame.requestId, decision: frame.decision, permission: frame.decision });
        waiter(String(frame.decision));
        return;
      }
      case "abort":
        this.aborted = true;
        for (const [requestId, resolve] of this.waiters) {
          this.event("interaction_resolved", { requestId, status: "cancelled" });
          resolve("cancelled");
        }
        this.waiters.clear();
        this.respond("abort", frame.id, true, { aborted: true });
        return;
      default:
        this.respond(String(frame.type), frame.id, false, undefined, "unsupported by test double");
    }
  }

  private async runTurn(message: string): Promise<void> {
    const scenario = scenarioFor(message);
    this.event("agent_start");
    this.event("turn_start");
    await sleep(5);
    if (scenario === "slow" || scenario === "slow-finish") return this.slowTurn(scenario === "slow-finish");
    if (scenario === "html") return this.textTurn(["<b>", "x</b>"]);
    return this.toolTurn();
  }

  private assistantStart(): void {
    this.emitFrame({ type: "event", event: { type: "message_start", message: { role: "assistant", content: [], stopReason: "pending" } } });
  }

  private async textTurn(parts: string[]): Promise<void> {
    this.assistantStart();
    for (const delta of parts) {
      await sleep(5);
      this.event("message_update", { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta } });
    }
    this.event("message_end", { message: { role: "assistant", content: [{ type: "text", text: parts.join("") }], stopReason: "stop", usage: { input: 40, output: 12 } } });
    this.event("agent_end", { messages: [] });
  }

  private async toolTurn(): Promise<void> {
    const toolCallId = "call_hello";
    this.assistantStart();
    this.event("message_end", {
      message: {
        role: "assistant",
        content: [{ type: "toolCall", id: toolCallId, name: "write", arguments: { path: "hello.txt", content: "hello\n" } }],
        stopReason: "toolUse",
        usage: { input: 30, output: 5 },
      },
    });
    this.event("tool_execution_start", { toolCallId, toolName: "write", args: { path: "hello.txt", content: "hello\n" } });
    const decision = await new Promise<string>((resolve) => {
      this.waiters.set("int-0", resolve);
      this.emitFrame({
        type: "interaction_request",
        request: {
          requestId: "int-0",
          kind: "permission",
          toolCallId,
          toolName: "write",
          title: "Allow write?",
          description: "Write hello.txt",
          risk: "medium",
          payload: { path: "hello.txt" },
          options: [
            { id: "allow_once", label: "Allow once", style: "primary" },
            { id: "deny", label: "Deny", style: "danger" },
          ],
          allowFreeText: false,
          multiSelect: false,
          createdAtMs: Date.now(),
        },
      });
    });
    if (this.aborted) return;
    this.emitFrame({ type: "interaction_resolved", requestId: "int-0", status: "answered", decision });
    this.event("tool_execution_end", {
      toolCallId,
      toolName: "write",
      result: { content: [{ type: "text", text: decision === "deny" ? "denied" : "wrote hello.txt" }], details: {} },
      isError: decision === "deny",
    });
    await this.textTurn(["hel", "lo"]);
  }

  private async slowTurn(finish: boolean): Promise<void> {
    this.assistantStart();
    if (finish) {
      await sleep(250);
      this.event("message_update", { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: "hel" } });
      await sleep(1250);
      if (this.aborted) return this.abortedEnd("hel");
      this.event("message_update", { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: "lo" } });
      this.event("message_end", { message: { role: "assistant", content: [{ type: "text", text: "hello" }], stopReason: "stop", usage: { input: 40, output: 12 } } });
      this.event("agent_end", { messages: [] });
      return;
    }
    while (!this.aborted) {
      await sleep(200);
      if (this.aborted) break;
      this.event("message_update", { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: "." } });
    }
    this.abortedEnd("");
  }

  private abortedEnd(text: string): void {
    this.event("message_end", { message: { role: "assistant", content: text ? [{ type: "text", text }] : [], stopReason: "aborted" } });
    this.event("agent_end", { messages: [] });
  }
}

// Socket factory for the lifecycle; every connection is a fresh scripted peer.
export const scriptedSocketFactory: SocketFactory = (url, options) => {
  if (!options.headers.authorization?.startsWith("Bearer ")) throw new Error("test double requires a bearer token");
  return new ScriptedAgentSocket(url, options) as unknown as AgentSocket;
};

export interface ScriptedSandboxes extends SandboxClient {
  /** Sandboxes that exist right now (created and not destroyed). */
  live(): string[];
}

// Fake sandbox: tracks labels so the launcher can prove deletion without OpenSandbox.
export function scriptedSandbox(): ScriptedSandboxes {
  const sandboxes = new Map<string, string>(); // id -> runId label
  let next = 0;
  return {
    async create(runId, signal) {
      if (signal.aborted) throw new Error("sandbox create aborted before request");
      next += 1;
      const id = `test-double-${next}`;
      sandboxes.set(id, runId);
      return { id };
    },
    async provision(id: string, _opts: ProvisionOptions): Promise<RunSandbox> {
      if (!sandboxes.has(id)) throw new Error("unknown sandbox");
      return {
        id,
        wssUrl: `wss://scripted-agent.invalid:8443/stream`,
        ca: "TEST-DOUBLE-CA",
        servername: "scripted-agent.invalid",
        agentToken: `test-double-token-${id}-0000000000`,
      };
    },
    async findByRun(runId) {
      return [...sandboxes].filter(([, label]) => label === runId).map(([id]) => id);
    },
    async destroy(id) {
      sandboxes.delete(id);
    },
    live: () => [...sandboxes.keys()],
  };
}
