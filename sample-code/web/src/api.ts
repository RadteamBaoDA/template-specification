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
  const res = await fetch(path, init);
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
