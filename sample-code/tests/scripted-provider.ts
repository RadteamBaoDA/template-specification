// TEST DOUBLE: a scripted OpenAI-compatible chat-completions server used by both E2E modes (default and --live-sandbox).
// Not a model. Behaviour is chosen from the request, never from a real model. Listens on 127.0.0.1 only.
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { adaptiveCases } from "./adaptive-cases.js";

export interface ScriptedProvider {
  /** Base URL to configure as the provider (ends in /v1). */
  baseUrl: string;
  /** Number of chat-completions requests served. */
  requests: () => number;
  close: () => Promise<void>;
}

interface ChatMessage {
  role?: string;
  content?: unknown;
}

// "slow" with no finish marker streams until the client disconnects (stop scenario).
// "slow-finish" streams slowly and then completes (reload scenario).
export function scenarioOf(messages: ChatMessage[]): "tool" | "question" | "length" | "final" | "slow" | "slow-finish" | "echo" {
  const last = [...messages].reverse().find((m) => m.role === "user");
  const text = typeof last?.content === "string" ? last.content : "";
  if (messages.some((m) => m.role === "tool")) return "final";
  if (text.includes("Choose colour")) return "question";
  if (text.includes("Truncated reply")) return "length";
  if (text.includes("<b>x</b>")) return "echo";
  if (text.includes("slow-finish")) return "slow-finish";
  if (text.includes("slow")) return "slow";
  return "tool";
}

function sse(res: ServerResponse, chunk: unknown): void {
  res.write(`data: ${JSON.stringify(chunk)}\n\n`);
}

function base(id: string) {
  return { id, object: "chat.completion.chunk", created: 0, model: "scripted-model" };
}

export async function startScriptedProvider(): Promise<ScriptedProvider> {
  let count = 0;
  const server: Server = createServer((req: IncomingMessage, res: ServerResponse) => {
    if (req.method !== "POST" || req.url !== "/v1/chat/completions") {
      res.writeHead(404, { "content-type": "application/json" }).end(JSON.stringify({ error: "not_found" }));
      return;
    }
    let raw = "";
    req.on("data", (d) => (raw += String(d)));
    req.on("end", () => {
      count++;
      const body = JSON.parse(raw || "{}") as { messages?: ChatMessage[] };
      const scenario = scenarioOf(body.messages ?? []);
      res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache", connection: "keep-alive" });
      const messages = body.messages ?? [];
      const task = adaptiveCases.find(c => messages.some(m => m.role === "user" && m.content === c.prompt));
      if (task) {
        const results = messages.filter(m => m.role === "tool").map(m => String(m.content));
        const action = [task.first, task.second][results.length];
        const guided = messages.some(m => m.role === "system" && String(m.content).includes(task.guidance));
        const valid = guided && (task.family !== "code" || !results.length || results[0].includes('"result":"312"'));
        const call = valid && action;
        const delta = call
          ? { role: "assistant", tool_calls: [{ index: 0, id: "step_" + results.length, type: "function",
              function: { name: action.name, arguments: JSON.stringify(action.args) } }] }
          : { role: "assistant", content: valid && results[1]?.includes(task.expected) ? task.expected : "Workflow or tool result mismatch" };
        sse(res, { ...base("adaptive"), choices: [{ index: 0, delta, finish_reason: null }] });
        sse(res, { ...base("adaptive"), choices: [{ index: 0, delta: {}, finish_reason: call ? "tool_calls" : "stop" }] });
        res.end("data: [DONE]\n\n");
        return;
      }
      if (scenario === "length") {
        sse(res, { ...base("cut"), choices: [{index: 0, delta: {role: "assistant", content: "partial"}, finish_reason: null}] });
        sse(res, { ...base("cut"), choices: [{index: 0, delta: {}, finish_reason: "length"}] });
        res.end("data: [DONE]\n\n");
        return;
      }
      if (scenario === "tool" || scenario === "question") return toolCall(res, scenario === "question");
      if (scenario === "final") return finalAnswer(res, body.messages ?? []);
      if (scenario === "echo") return echoAnswer(res);
      return slowStream(res, scenario === "slow-finish");
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()));
  const { port } = server.address() as AddressInfo;
  return {
    baseUrl: `http://127.0.0.1:${port}/v1`,
    requests: () => count,
    close: () => new Promise<void>((resolve) => {
      server.closeAllConnections();
      server.close(() => resolve());
    }),
  };
}

// First response: a harmless workspace write, which the sandbox agent must run through its permission gate.
function toolCall(res: ServerResponse, question: boolean): void {
  const fn = question
    ? { name: "ask_user", arguments: JSON.stringify({question:"Choose colour",options:[{id:"red",label:"Red"}],allowFreeText:true}) }
    : { name: "write", arguments: JSON.stringify({path:"hello.txt",content:"hello\n"}) };
  const id = "chatcmpl-tool";
  sse(res, { ...base(id), choices: [{ index: 0, delta: { role: "assistant", tool_calls: [{ index: 0, id: "call_hello", type: "function", function: fn }] }, finish_reason: null }] });
  sse(res, { ...base(id), choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }], usage: { prompt_tokens: 30, completion_tokens: 5, total_tokens: 35 } });
  res.end("data: [DONE]\n\n");
}

// Second response: proves the tool result reached the provider, then streams the answer in two chunks.
function finalAnswer(res: ServerResponse, messages: ChatMessage[]): void {
  const id = "chatcmpl-final";
  const question = messages.some(m => m.role === "user" && String(m.content).includes("Choose colour"));
  if (!messages.some((m) => m.role === "tool" && (!question || JSON.stringify(m.content).includes("blue")))) {
    sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "missing tool result" }, finish_reason: "stop" }] });
    res.end("data: [DONE]\n\n");
    return;
  }
  sse(res, { ...base(id), choices: [{ index: 0, delta: { role: "assistant", content: "hel" }, finish_reason: null }] });
  sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "lo" }, finish_reason: null }] });
  sse(res, { ...base(id), choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 40, completion_tokens: 12, total_tokens: 52 } });
  res.end("data: [DONE]\n\n");
}

// Plain text that contains markup: the browser must show it literally.
function echoAnswer(res: ServerResponse): void {
  const id = "chatcmpl-echo";
  sse(res, { ...base(id), choices: [{ index: 0, delta: { role: "assistant", content: "<b>" }, finish_reason: null }] });
  sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "x</b>" }, finish_reason: null }] });
  sse(res, { ...base(id), choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 20, completion_tokens: 6, total_tokens: 26 } });
  res.end("data: [DONE]\n\n");
}

// Streams one chunk every 250 ms. Ends only for slow-finish; otherwise runs until the client goes away.
function slowStream(res: ServerResponse, finish: boolean): void {
  const id = "chatcmpl-slow";
  let n = 0;
  const timer = setInterval(() => {
    if (finish && n === 1) sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "hel" }, finish_reason: null }] });
    else if (finish && n === 6) {
      sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "lo" }, finish_reason: null }] });
      sse(res, { ...base(id), choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 40, completion_tokens: 12, total_tokens: 52 } });
      res.end("data: [DONE]\n\n");
      clearInterval(timer);
      return;
    } else if (!finish) sse(res, { ...base(id), choices: [{ index: 0, delta: { content: "." }, finish_reason: null }] });
    n++;
  }, 250);
  // Only the response closing means the client went away: a request "close" fires as soon as the body is read.
  res.on("close", () => clearInterval(timer));
}
