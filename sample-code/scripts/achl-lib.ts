// Operator-side helpers shared by the traffic job and the live loop: an authenticated fetch against the running app
// and one verified run driven through the same public API a user would use.
import type { DatabaseSync } from "node:sqlite";
import { listFixtures } from "../app/achl/fixtures.js";
import { loadTemplates } from "../app/achl/suggest.js";
import type { FixtureTask } from "../app/achl/templates.js";

export const baseUrl = (env: NodeJS.ProcessEnv = process.env): string => env.ACHL_BASE_URL || `http://127.0.0.1:${env.AGENT_MGMT_PORT || 8787}`;

export function client(env: NodeJS.ProcessEnv = process.env) {
  const token = env.AGENT_OPERATOR_TOKEN ?? "";
  const base = baseUrl(env);
  return async (method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<{ status: number; json: any }> => {
    const res = await fetch(base + path, {
      method,
      headers: { Authorization: `Bearer ${token}`, ...(body !== undefined && !(body instanceof Uint8Array) ? { "Content-Type": "application/json" } : {}), ...headers },
      body: body === undefined ? undefined : body instanceof Uint8Array ? Buffer.from(body) : JSON.stringify(body),
    });
    return { status: res.status, json: await res.json().catch(() => null) };
  };
}

export type Api = ReturnType<typeof client>;
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** Uploads the fixture's input files and starts one synthetic_traffic run. Returns the session id (409 slot_busy is retried). */
export async function postFixtureRun(api: Api, db: DatabaseSync, fixture: FixtureTask, providerId: string, label: string): Promise<string> {
  const template = loadTemplates(db).find((t) => t.family === fixture.family);
  if (!template) throw new Error("template_not_found");
  const conversationId = `${label}-${fixture.id}`.replace(/[^\w.-]/g, "-").slice(0, 100);
  const fileIds: string[] = [];
  for (const [name, text] of Object.entries(fixture.inputs)) {
    const up = await api("POST", "/api/achl/files", new TextEncoder().encode(text), { "x-file-name": encodeURIComponent(name.split("/").pop()!), "x-template-id": template.id, "x-conversation-id": conversationId, "Content-Type": "application/octet-stream" });
    if (up.status !== 201) throw new Error(`upload_failed_${up.status}`);
    fileIds.push(up.json.id);
  }
  for (let attempt = 0; attempt < 120; attempt++) {
    const r = await api("POST", "/api/achl/runs", { conversationId, templateId: template.id, providerId, params: { task: fixture.prompt }, fileIds, origin: "synthetic_traffic" });
    if (r.status === 202) return r.json.id as string;
    if (r.status !== 409) throw new Error(`run_refused_${r.status}`);
    await sleep(5000);
  }
  throw new Error("slot_busy_timeout");
}

/** Waits for the session to leave its live states. Returns its terminal status. */
export async function waitSession(api: Api, id: string, timeoutMs = 20 * 60_000): Promise<string> {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    const s = await api("GET", `/api/agent/sessions/${id}`);
    if (s.status === 200 && ["completed", "failed", "cancelled"].includes(s.json.status)) return s.json.status as string;
    await sleep(3000);
  }
  throw new Error("session_timeout");
}

export const approvedDevFixtures = (db: DatabaseSync, family?: string): FixtureTask[] =>
  listFixtures(db, { split: "dev", status: "approved", ...(family ? { family: family as never } : {}) });
