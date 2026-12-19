// TEST DOUBLE: replaces the OpenSandbox sandbox and the Rust agent transport in the default E2E mode.
// It emits frames in the rust-lightweight-agent wss-serve shape (see ../rust-lightweight-agent/src/wss_stream.rs).
// Model calls go through the real scoped model proxy to the scripted local provider. It is not the agent and proves nothing about model or tool quality. Runtime label: "test-double sandbox+agent".
import { EventEmitter } from "node:events";
import type { AgentSocket, SocketFactory, SocketOptions } from "../app/agent.js";
import type { ProvisionOptions, RunSandbox, SandboxClient } from "../app/sandbox.js";

export const TEST_DOUBLE_LABEL = "test-double sandbox+agent";

type Frame = Record<string, any>;

class ScriptedAgentSocket extends EventEmitter implements AgentSocket {
  private seq = 0;
  private aborted = false;
  private answer = "";
  private turn: Promise<void> | null = null;
  private controller = new AbortController();
  private readonly waiters = new Map<string, (decision: string) => void>();

  constructor(readonly url: string, readonly options: SocketOptions, private readonly proxy: ProxyAccess) {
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
        this.answer = frame.text ?? "";
        waiter(String(frame.decision));
        return;
      }
      case "abort":
        this.aborted = true;
        this.controller.abort();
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

  // One agent turn. Every model call goes through the real scoped proxy; the provider behind it is the scripted local server.
  private async runTurn(message: string): Promise<void> {
    this.event("agent_start");
    this.event("turn_start");
    const messages: ChatMessage[] = [{ role: "user", content: message }];
    try {
      for (let round = 0; round < 3 && !this.aborted; round++) {
        const reply = await this.modelCall(messages);
        const call = reply.toolCalls[0];
        if (!call) return this.finishTurn(reply);
        // Tool round: surface the call and its permission request, then feed the result back like the real agent loop.
        this.event("message_end", {
          message: { role: "assistant", content: [{ type: "toolCall", id: call.id, name: call.name, arguments: call.args }], stopReason: "toolUse", usage: reply.usage },
        });
        const decision = await this.runTool(call);
        if (this.aborted) break;
        messages.push(
          { role: "assistant", content: null, tool_calls: [{ id: call.id, type: "function", function: { name: call.name, arguments: JSON.stringify(call.args) } }] },
          { role: "tool", tool_call_id: call.id, content: call.name === "ask_user" ? this.answer : decision === "deny" ? "denied" : "wrote hello.txt" },
        );
      }
    } catch (err) {
      if (!this.aborted) {
        this.event("message_end", { message: { role: "assistant", content: [], stopReason: "error", errorMessage: (err as Error).message } });
        this.event("agent_end", { messages: [] });
        return;
      }
    }
    this.event("message_end", { message: { role: "assistant", content: [], stopReason: "aborted" } });
    this.event("agent_end", { messages: [] });
  }

  private finishTurn(reply: ModelReply): void {
    const stopReason = this.aborted ? "aborted" : reply.truncated ? "length" : "stop";
    this.event("message_end", {
      message: { role: "assistant", content: reply.text ? [{ type: "text", text: reply.text }] : [], stopReason, ...(this.aborted ? {} : { usage: reply.usage }) },
    });
    this.event("agent_end", { messages: [] });
  }

  // POSTs to the proxy and streams the SSE back as text_delta frames. Usage comes from the final chunk.
  private async modelCall(messages: ChatMessage[]): Promise<ModelReply> {
    const { proxyBaseUrl, bearer, model } = this.proxy;
    const reply: ModelReply = { text: "", toolCalls: [], usage: { input: 0, output: 0 } };
    this.controller = new AbortController();
    this.assistantStart();
    try {
      const res = await fetch(`${proxyBaseUrl}/chat/completions`, {
        method: "POST",
        headers: { authorization: `Bearer ${bearer}`, "content-type": "application/json", accept: "text/event-stream" },
        body: JSON.stringify({ model, stream: true, stream_options: { include_usage: true }, messages }),
        signal: this.controller.signal,
      });
      if (!res.ok || !res.body) throw new Error(`proxy answered ${res.status}`);
      const decoder = new TextDecoder();
      let buffer = "";
      const partial = new Map<number, { id: string; name: string; args: string }>();
      for await (const part of res.body as unknown as AsyncIterable<Uint8Array>) {
        buffer += decoder.decode(part, { stream: true });
        for (;;) {
          const end = buffer.indexOf("\n\n");
          if (end < 0) break;
          const line = buffer.slice(0, end).replace(/^data: /, "");
          buffer = buffer.slice(end + 2);
          if (line === "[DONE]") continue;
          const chunk = JSON.parse(line) as { choices?: { finish_reason?: string; delta?: { content?: string; tool_calls?: { index: number; id?: string; function?: { name?: string; arguments?: string } }[] } }[]; usage?: { prompt_tokens?: number; completion_tokens?: number } };
          if (chunk.choices?.[0]?.finish_reason === "length") reply.truncated = true;
          const delta = chunk.choices?.[0]?.delta;
          if (delta?.content) {
            reply.text += delta.content;
            this.event("message_update", { assistantMessageEvent: { type: "text_delta", contentIndex: 0, delta: delta.content } });
          }
          for (const t of delta?.tool_calls ?? []) {
            const cur = partial.get(t.index) ?? { id: "", name: "", args: "" };
            partial.set(t.index, { id: t.id ?? cur.id, name: t.function?.name ?? cur.name, args: cur.args + (t.function?.arguments ?? "") });
          }
          if (chunk.usage) reply.usage = { input: chunk.usage.prompt_tokens ?? 0, output: chunk.usage.completion_tokens ?? 0 };
        }
      }
      reply.toolCalls = [...partial.values()].map((t) => ({ id: t.id, name: t.name, args: JSON.parse(t.args || "{}") as Frame }));
    } catch (err) {
      if (!this.aborted) throw err;
    }
    return reply;
  }

  private async runTool(call: ToolCall): Promise<string> {
    this.event("tool_execution_start", { toolCallId: call.id, toolName: call.name, args: call.args });
    const decision = await new Promise<string>((resolve) => {
      this.waiters.set("int-0", resolve);
      this.emitFrame({
        type: "interaction_request",
        request: call.name === "ask_user" ? {
          requestId: "int-0", kind: "question", title: call.args.question,
          options: call.args.options, allowFreeText: call.args.allowFreeText,
        } : {
          requestId: "int-0",
          kind: "permission",
          toolCallId: call.id,
          toolName: call.name,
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
    if (this.aborted) return decision;
    this.emitFrame({ type: "interaction_resolved", requestId: "int-0", status: "answered", decision });
    this.event("tool_execution_end", {
      toolCallId: call.id,
      toolName: call.name,
      result: { content: [{ type: "text", text: decision === "deny" ? "denied" : "wrote hello.txt" }], details: {} },
      isError: decision === "deny",
    });
    return decision;
  }

  private assistantStart(): void {
    this.emitFrame({ type: "event", event: { type: "message_start", message: { role: "assistant", content: [], stopReason: "pending" } } });
  }
}

interface ChatMessage {
  role: string;
  content?: string | null;
  tool_call_id?: string;
  tool_calls?: unknown[];
}
interface ToolCall {
  id: string;
  name: string;
  args: Frame;
}
interface ModelReply {
  truncated?: boolean;
  text: string;
  toolCalls: ToolCall[];
  usage: { input: number; output: number };
}

/** Scoped proxy access that provision() received for one sandbox. */
interface ProxyAccess {
  proxyBaseUrl: string;
  bearer: string;
  model: string;
}

export interface ScriptedSandboxes extends SandboxClient {
  /** Sandboxes that exist right now (created and not destroyed). */
  live(): string[];
  /** Socket factory for the lifecycle; each connection is a fresh scripted peer bound to its sandbox's proxy grant. */
  socketFactory: SocketFactory;
}

// Fake sandbox: tracks labels so the launcher can prove deletion without OpenSandbox.
// provision() keeps the scoped proxy access it is given; the scripted agent then calls the real proxy with it.
export function scriptedSandbox(): ScriptedSandboxes {
  const sandboxes = new Map<string, string>(); // id -> runId label
  const proxies = new Map<string, ProxyAccess>();
  let next = 0;
  return {
    async create(runId, signal) {
      if (signal.aborted) throw new Error("sandbox create aborted before request");
      next += 1;
      const id = `test-double-${next}`;
      sandboxes.set(id, runId);
      return { id };
    },
    async provisionAchl(): Promise<RunSandbox> {
      throw new Error("not used by the scripted sandbox");
    },
    async provision(id: string, opts: ProvisionOptions): Promise<RunSandbox> {
      if (!sandboxes.has(id)) throw new Error("unknown sandbox");
      proxies.set(id, { proxyBaseUrl: opts.proxyBaseUrl, bearer: opts.bearer, model: opts.model });
      return {
        id,
        wssUrl: `wss://scripted-agent.invalid:8443/stream?sandbox=${id}`,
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
      proxies.delete(id);
    },
    live: () => [...sandboxes.keys()],
    socketFactory(url, options) {
      if (!options.headers.authorization?.startsWith("Bearer ")) throw new Error("test double requires a bearer token");
      const proxy = proxies.get(new URL(url).searchParams.get("sandbox") ?? "");
      if (!proxy) throw new Error("test double: sandbox was not provisioned");
      return new ScriptedAgentSocket(url, options, proxy) as unknown as AgentSocket;
    },
  };
}
