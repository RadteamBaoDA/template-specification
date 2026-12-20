export type Json = Record<string, unknown>;

export interface UiEvent {
  seq: number;
  type: string;
  data: Json;
}

export interface ToolView {
  toolCallId: string;
  name: string;
  summary: string;
  status: "running" | "finished";
  isError?: boolean;
  durationMs?: number;
  exitCode?: number;
  outputBytes?: number;
  preview?: string;
  truncated?: boolean;
}

export interface Choice {
  id: string;
  label: string;
}

export interface InteractionView {
  requestId: string;
  kind: string;
  summary: string;
  decisions: string[];
  choices?: Choice[];
  multiSelect?: boolean;
  allowFreeText?: boolean;
  status: "pending" | "resolved";
  /** Backend resolution: answered | cancelled | expired. */
  resolution?: string;
}

export interface TrackerView {
  id: string;
  status: string;
  summary: string;
}

export interface Usage {
  inputTokens: number | null;
  outputTokens: number | null;
}

export interface AchlFile {
  id: string;
  name: string;
  scanStatus: string;
}

/**
 * Verified-run result card data (achl.result). The checker may also report free-text limitations; the card renders only
 * NOT_CHECKED:<checkId> and names_not_checked as such and maps anything else to a fixed phrase. conversationId is the run's own.
 */
export interface AchlResult {
  status: string;
  checks: { checkId: string; verdict: string }[];
  releaseId: string | null;
  conversationId: string | null;
  files: AchlFile[];
  limitations: string[];
}

export interface UiState {
  lastSeq: number;
  /** Set when an event arrived after a missing seq. Caller must reopen from lastSeq. */
  gap: boolean;
  /** Concatenated current assistant text. */
  text: string;
  /** Assistant text keyed by `${messageId}#${contentIndex}`, in arrival order. */
  parts: Record<string, string>;
  tools: Record<string, ToolView>;
  interactions: Record<string, InteractionView>;
  plan: Record<string, TrackerView>;
  subagents: Record<string, TrackerView>;
  usage?: Usage;
  harness?: {
    family: string;
    stages: string[];
    active?: number | null;
    deferred?: number | null;
    calls?: number | null;
    errors?: number | null;
    repairs?: number | null;
    checks?: number | null;
    verificationCalls?: number | null;
    semanticVerified?: boolean | null;
    requests?: number | null;
  };
  status?: string;
  /** run.status history in arrival order. */
  timeline: { seq: number; status: string }[];
  cleanup?: string;
  finished: boolean;
  outcome?: string;
  elapsedMs?: number;
  errorCode?: string | null;
  /** Verified-run stage names (achl.stage) in arrival order. */
  achlStages: string[];
  achlResult?: AchlResult;
}

export const initialState: UiState = {
  lastSeq: 0,
  gap: false,
  text: "",
  parts: {},
  tools: {},
  interactions: {},
  plan: {},
  subagents: {},
  timeline: [],
  finished: false,
  achlStages: [],
};

const str = (v: unknown): string => (typeof v === "string" ? v : "");
const num = (v: unknown): number | null => (typeof v === "number" ? v : null);

function upsert<T extends { id: string }>(map: Record<string, T>, item: T): Record<string, T> {
  return { ...map, [item.id]: { ...map[item.id], ...item } };
}

/**
 * Pure reducer. Duplicate seq values are ignored. A seq beyond lastSeq+1 sets `gap`
 * and is NOT applied; the caller reopens the stream from lastSeq.
 */
export function applyEvent(state: UiState, event: UiEvent): UiState {
  if (event.seq <= state.lastSeq) return state;
  if (event.seq > state.lastSeq + 1) return { ...state, gap: true };

  const d = event.data;
  const base: UiState = { ...state, lastSeq: event.seq, gap: false };

  switch (event.type) {
    case "adaptive.progress":
      return { ...base, ...(d.stage === "repair" || d.stage === "artifact_repair" ? { text: "", parts: {} } : {}),
        harness: { ...state.harness, family: str(d.family),
        stages: [...(state.harness?.stages ?? []).slice(-31), str(d.stage)] } };
    case "adaptive.selection":
      return state.harness ? { ...base, harness: { ...state.harness, active: num(d.active), deferred: num(d.deferred) } } : base;
    case "adaptive.metrics":
      return state.harness ? { ...base, harness: { ...state.harness, requests: num(d.requests), calls: num(d.calls),
        verificationCalls: num(d.verificationCalls),
        semanticVerified: typeof d.semanticVerified === "boolean" ? d.semanticVerified : null,
        errors: num(d.errors), repairs: num(d.repairs), checks: num(d.checks) } } : base;
    case "message.delta": {
      // Partial text is keyed by message and content index; the final snapshot replaces it.
      const key = `${str(d.messageId)}#${num(d.contentIndex) ?? 0}`;
      const parts = { ...state.parts, [key]: (state.parts[key] ?? "") + str(d.delta) };
      return withText(base, parts);
    }
    case "message.completed": {
      const key = `${str(d.messageId)}#${num(d.contentIndex) ?? 0}`;
      const parts = { ...state.parts, [key]: str(d.text) };
      return withText(base, parts);
    }
    case "tool.started":
    case "tool.updated":
    case "tool.finished": {
      const id = str(d.toolCallId);
      const prev = state.tools[id];
      const next = {
        toolCallId: id,
        name: str(d.name) || prev?.name || "",
        summary: str(d.summary) || prev?.summary || "",
        status: event.type === "tool.finished" ? ("finished" as const) : (prev?.status ?? "running"),
        durationMs: num(d.durationMs) ?? prev?.durationMs,
        exitCode: num(d.exitCode) ?? prev?.exitCode,
        outputBytes: num(d.outputBytes) ?? prev?.outputBytes,
        preview: str(d.preview) || prev?.preview,
        truncated: d.truncated === true || prev?.truncated,
        ...(event.type === "tool.finished" ? { isError: d.isError === true } : {}),
      };
      return { ...base, tools: { ...state.tools, [id]: { ...prev, ...next } } };
    }
    case "interaction.requested":
      return {
        ...base,
        interactions: {
          ...state.interactions,
          [str(d.requestId)]: {
            requestId: str(d.requestId),
            kind: str(d.kind),
            summary: str(d.summary),
            decisions: Array.isArray(d.decisions) ? (d.decisions as string[]) : [],
            choices: Array.isArray(d.choices) ? d.choices.filter(isChoice) : undefined,
            multiSelect: d.multiSelect === true,
            allowFreeText: d.allowFreeText === true,
            status: "pending",
          },
        },
      };
    case "interaction.resolved": {
      const id = str(d.requestId);
      const prev = state.interactions[id];
      if (!prev) return base;
      return { ...base, interactions: { ...state.interactions, [id]: { ...prev, status: "resolved", resolution: str(d.status) || undefined } } };
    }
    case "plan.updated":
      return { ...base, plan: upsert(state.plan, tracker(d)) };
    case "subagent.updated":
      return { ...base, subagents: upsert(state.subagents, tracker(d)) };
    case "usage.updated": {
      const input = num(d.inputTokens);
      const output = num(d.outputTokens);
      // Null means unknown, never zero. Keep prior values for fields the event does not report.
      if (input === null && output === null && !state.usage) return base;
      return {
        ...base,
        usage: {
          inputTokens: input ?? state.usage?.inputTokens ?? null,
          outputTokens: output ?? state.usage?.outputTokens ?? null,
        },
      };
    }
    case "run.status":
      return {
        ...base,
        status: str(d.status),
        timeline: [...state.timeline, { seq: event.seq, status: str(d.status) }],
        cleanup: str(d.cleanup) || state.cleanup,
      };
    case "run.finished":
      return {
        ...base,
        finished: true,
        status: str(d.outcome),
        interactions: Object.fromEntries(Object.entries(state.interactions).map(([id, item]) =>
          [id, item.status === "pending" ? { ...item, status: "resolved", resolution: "cancelled" } : item]
        )),
        outcome: str(d.outcome),
        cleanup: str(d.cleanup),
        elapsedMs: num(d.elapsedMs) ?? undefined,
        errorCode: typeof d.errorCode === "string" ? d.errorCode : null,
      };
    case "achl.stage":
      return { ...base, achlStages: [...state.achlStages, str(d.stage)] };
    case "achl.result":
      return { ...base, achlResult: achlResult(d) };
    default:
      return base; // unknown types advance the cursor and change nothing visible
  }
}

const rec = (v: unknown): Json | null => (typeof v === "object" && v !== null ? (v as Json) : null);

function achlResult(d: Json): AchlResult {
  const items = (v: unknown): Json[] => (Array.isArray(v) ? v.map(rec).filter((x): x is Json => x !== null) : []);
  return {
    status: str(d.status),
    checks: items(d.checks)
      .filter((c) => typeof c.checkId === "string")
      .map((c) => ({ checkId: str(c.checkId), verdict: str(c.verdict) })),
    releaseId: str(d.releaseId) || null,
    conversationId: str(d.conversationId) || null,
    files: items(d.files)
      .filter((f) => typeof f.id === "string")
      .map((f) => ({ id: str(f.id), name: str(f.name), scanStatus: str(f.scanStatus) })),
    limitations: Array.isArray(d.limitations) ? d.limitations.filter((l): l is string => typeof l === "string") : [],
  };
}

function isChoice(c: unknown): c is Choice {
  const o = c as Choice | null;
  return typeof o === "object" && o !== null && typeof o.id === "string" && typeof o.label === "string";
}

function tracker(d: Json): TrackerView {
  return { id: str(d.id), status: str(d.status), summary: str(d.summary) };
}

function withText(state: UiState, parts: Record<string, string>): UiState {
  // Content blocks of one message join directly; separate messages get a blank line.
  let text = "";
  let prev: string | null = null;
  for (const [key, part] of Object.entries(parts)) {
    const msg = key.slice(0, key.lastIndexOf("#"));
    if (prev !== null && msg !== prev) text += "\n\n";
    text += part;
    prev = msg;
  }
  return { ...state, parts, text };
}
