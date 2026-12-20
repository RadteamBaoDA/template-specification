// Same-origin management API. Never persists the operator token or provider keys in browser storage.
import type { UiEvent } from "./events";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

export interface Provider {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  hasKey: boolean;
  /** True when the row is seeded from AGENT_MODELS: the server refuses edit and delete. */
  envManaged: boolean;
}

export interface ProviderInput {
  name?: string;
  baseUrl?: string;
  model?: string;
  /** Omitted keeps the stored key, null clears it, a string replaces it. */
  apiKey?: string | null;
}

export interface SessionSummary {
  id: string;
  modelLabel?: string;
  prompt: string;
  status: string;
  outcome?: string | null;
  cleanup?: string | null;
  /** Sanitized reason a pending cleanup is not done yet. */
  cleanupReason?: string | null;
  /** Epoch milliseconds. */
  createdAt?: number;
}

export const ACTIVE = new Set(["starting", "running", "waiting", "cleaning"]);

const CLEANUP_HINTS: Record<string, string> = {
  opensandbox_unreachable: "OpenSandbox unreachable; retrying cleanup",
  destroy_unconfirmed: "Sandbox deletion not yet confirmed; retrying",
  ambiguous_create_wait: "Sandbox creation outcome unknown; slot held until sandbox deletion or operator verification",
};

/** Operator-facing text for a pending-cleanup reason; null when there is none or it is unknown. */
export const cleanupHint = (reason: string | null | undefined): string | null => (reason ? (CLEANUP_HINTS[reason] ?? null) : null);

/** Reload: reattach to the newest run while it is active or its sandbox cleanup is still pending. */
export const shouldAdopt = (s: SessionSummary | undefined): boolean => !!s && (ACTIVE.has(s.status) || s.cleanup === "pending");

/** Text for a 409 slot_busy: names the pending cleanup reason when the newest run has one. */
export function slotBusyMessage(sessions: SessionSummary[]): string {
  const hint = sessions[0]?.cleanup === "pending" ? cleanupHint(sessions[0].cleanupReason) : null;
  return hint ? `Previous run's sandbox cleanup is pending: ${hint}` : "A run is already active. Wait for it to finish.";
}

/** Fired on any 401 from the management API so the shell can show the login screen. */
export const UNAUTHORIZED_EVENT = "agent:unauthorized";

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const init: RequestInit = { method, credentials: "same-origin" };
  if (body !== undefined) {
    init.headers = { "content-type": "application/json" };
    init.body = JSON.stringify(body);
  }
  return unwrap<T>(await fetch(path, init), path);
}

async function unwrap<T>(res: Response, path: string): Promise<T> {
  if (res.status === 401 && path !== "/api/login") {
    window.dispatchEvent(new Event(UNAUTHORIZED_EVENT));
  }
  if (res.status === 204) return undefined as T;
  const text = await res.text();
  let data: unknown;
  try {
    data = text ? JSON.parse(text) : undefined;
  } catch {
    data = undefined;
  }
  if (!res.ok) {
    const msg = (data as { error?: unknown } | undefined)?.error;
    throw new ApiError(res.status, typeof msg === "string" ? msg : `Request failed (${res.status})`);
  }
  return data as T;
}

export const login = (token: string) => request<void>("POST", "/api/login", { token });

export const listProviders = () => request<Provider[]>("GET", "/api/providers");
export const createProvider = (input: Required<Pick<ProviderInput, "name" | "baseUrl" | "model">> & { apiKey?: string }) =>
  request<Provider>("POST", "/api/providers", input);
export const updateProvider = (id: string, input: ProviderInput) =>
  request<Provider>("PATCH", `/api/providers/${encodeURIComponent(id)}`, input);
export const deleteProvider = (id: string) => request<void>("DELETE", `/api/providers/${encodeURIComponent(id)}`);

export const listSessions = () => request<SessionSummary[]>("GET", "/api/agent/sessions");
export const getSession = (id: string) => request<SessionSummary>("GET", `/api/agent/sessions/${encodeURIComponent(id)}`);
export const startSession = (providerId: string, message: string) =>
  request<{ id: string }>("POST", "/api/agent/sessions", { providerId, message });
export const stopSession = (id: string) => request<void>("POST", `/api/agent/sessions/${encodeURIComponent(id)}/stop`);
export interface InteractionReply {
  requestId: string;
  decision: string;
  text?: string;
  selected?: string[];
}
export const respondInteraction = (id: string, reply: InteractionReply) =>
  request<void>("POST", `/api/agent/sessions/${encodeURIComponent(id)}/interactions`, reply);

/** Opens the SSE stream from `after`. The caller closes it on run.finished or on a gap. */
export function openEvents(
  id: string,
  after: number,
  onEvent: (event: UiEvent) => void,
  onError: (source: EventSource) => void,
): EventSource {
  const source = new EventSource(`/api/agent/sessions/${encodeURIComponent(id)}/events?after=${after}`, {
    withCredentials: true,
  });
  source.onmessage = (msg: MessageEvent<string>) => {
    try {
      onEvent(JSON.parse(msg.data) as UiEvent);
    } catch {
      // A malformed frame is dropped; the sequence check catches any resulting gap.
    }
  };
  source.onerror = () => onError(source);
  return source;
}

// ---- verified-run mode (ACHL user API, /api/achl) -------------------------------------------------------------------

export interface TemplateSummary {
  id: string;
  revision: number;
  family: string;
  language: string;
  permittedSources: string[];
  outputContract: string;
}

export type ScanStatus = "pending" | "clean" | "pii_warn" | "secret_blocked" | "scan_failed";

export const listTemplates = () => request<TemplateSummary[]>("GET", "/api/achl/templates");

export const suggestTemplate = (message: string, fileTypes: string[]) =>
  request<{ templateId?: string }>("POST", "/api/achl/suggest", { message, fileTypes });

/** Raw upload bound to one conversation. The name is percent-encoded because header values are latin-1 only. */
export async function uploadFile(file: File, conversationId: string): Promise<{ id: string; scanStatus: ScanStatus }> {
  const res = await fetch("/api/achl/files", {
    method: "POST",
    credentials: "same-origin",
    headers: {
      "content-type": "application/octet-stream",
      "x-file-name": encodeURIComponent(file.name),
      "x-conversation-id": conversationId,
    },
    body: file,
  });
  return unwrap(res, "/api/achl/files");
}

/** Downloads one output. Sends the conversation header, so it is a fetch and a blob, not a bare link. */
export async function downloadFile(id: string, conversationId: string, confirmPii: boolean): Promise<Blob> {
  const path = `/api/achl/files/${encodeURIComponent(id)}${confirmPii ? "?confirmPii=1" : ""}`;
  const res = await fetch(path, { credentials: "same-origin", headers: { "x-conversation-id": conversationId } });
  if (!res.ok) {
    if (res.status === 401) window.dispatchEvent(new Event(UNAUTHORIZED_EVENT));
    const data = (await res.json().catch(() => undefined)) as { error?: unknown } | undefined;
    throw new ApiError(res.status, typeof data?.error === "string" ? data.error : `Request failed (${res.status})`);
  }
  return res.blob();
}

export interface VerifiedRunInput {
  conversationId: string;
  templateId: string;
  providerId: string;
  params: Record<string, string>;
  fileIds: string[];
}
export const startVerifiedRun = (input: VerifiedRunInput) => request<{ id: string }>("POST", "/api/achl/runs", input);

export type Vote = "up" | "down";
export type FeedbackReason = "wrong_result" | "missing_part" | "bad_format" | "other";
export const sendFeedback = (runId: string, vote: Vote, reason?: FeedbackReason) =>
  request<void>("POST", `/api/achl/runs/${encodeURIComponent(runId)}/feedback`, { vote, reason });

// ---- ACHL admin (operator token; /api/achl/admin) -------------------------------------------------------------------

const admin = <T>(method: string, path: string, body?: unknown) => request<T>(method, `/api/achl/admin${path}`, body);

export interface AdminCell {
  cell: string;
  deployment: { revision: number; stable: string | null; candidate: string | null; percent: number; stageStartedAt: number | null; profile: string };
  rates: { candidate: number | null; stable: number | null };
  runsByOrigin?: Record<string, number>;
  flags: { needs_fixture: boolean; feedback_down_high: boolean };
}
export interface AdminRelease {
  digest: string;
  parent: string | null;
  cell: string;
  status: string;
  riskClass: string;
  itemIds: string[];
  studyId: string | null;
  evaluationId: string | null;
  createdAt: number;
}
export interface AdminFixture {
  id: string;
  revision: number;
  family: string;
  codes: string[];
  split: string;
  status: string;
  origin: string;
}
export interface AdminAuditRow {
  id: number;
  actor: string;
  policy: string | null;
  reasons: string[] | null;
  digests: string[] | null;
  revision: number | null;
  created_at: number;
}

export const adminProfile = () => admin<{ profile: string }>("GET", "/profile");
export const adminCells = () => admin<AdminCell[]>("GET", "/cells");
export const adminRelease = (digest: string) => admin<AdminRelease>("GET", `/releases/${encodeURIComponent(digest)}`);
export const adminApprove = (digest: string, expectedRevision: number) =>
  admin<{ digest: string; status: string }>("POST", `/releases/${encodeURIComponent(digest)}/approve`, { expectedRevision });
export const adminPause = (cell: string, expectedRevision: number) =>
  admin<{ cell: string; revision: number; percent: number }>("POST", `/cells/${encodeURIComponent(cell)}/pause`, { expectedRevision });
export const adminRollback = (cell: string, expectedRevision: number) =>
  admin<{ cell: string; outcome: string }>("POST", `/cells/${encodeURIComponent(cell)}/rollback`, { expectedRevision });
export const adminFixtures = () => admin<AdminFixture[]>("GET", "/fixtures");
export const adminFixtureApprove = (id: string) => admin<{ id: string; status: string }>("POST", `/fixtures/${encodeURIComponent(id)}/approve`);
export const adminFixtureRevoke = (id: string) => admin<{ id: string; status: string }>("POST", `/fixtures/${encodeURIComponent(id)}/revoke`);
export const adminSetRole = (role: "editor" | "selector", providerId: string) => admin<void>("PUT", `/roles/${role}`, { providerId });
export const adminSetBudget = (limitUsd: number) => admin<void>("PUT", "/budget", { limitUsd });
export const adminReleaseFile = (id: string) => admin<{ id: string; released: boolean }>("POST", `/files/${encodeURIComponent(id)}/release`);
export const adminAudit = (limit = 100) => admin<AdminAuditRow[]>("GET", `/audit?limit=${limit}`);
