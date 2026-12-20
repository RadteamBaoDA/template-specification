// Env-seeded models (AGENT_MODELS + AGENT_MODEL_<NAME>_*). Env only SEEDS the database at boot; runtime model calls read the providers row.
// Every error names the variable and never echoes a value (an API key must not reach a log or an exception message).
import { isIP } from "node:net";

export type ModelKind = "frontier" | "local";

export interface EnvModel {
  name: string;
  kind: ModelKind;
  baseUrl: string;
  model: string;
  /** Non-enumerable: invisible to JSON.stringify, spread and console output. */
  readonly apiKey: string | null;
  priceInUsdPerMtok: number;
  priceOutUsdPerMtok: number;
  /** Optional model limits seeded into the route; null = the route default. */
  contextWindow: number | null;
  maxOutputTokens: number | null;
}

export interface EnvModelConfig {
  models: EnvModel[];
  editorModel: string | null;
  budgetUsd: number | null;
}

const NAME = /^[a-z0-9_-]{1,32}$/;
const MAX_MODELS = 32;
const MAX_PRICE = 10_000; // same cap as PUT /routes

/** Loopback, RFC 1918 and host.docker.internal; a bare IPv6 ::1. Hostnames are not resolved (no DNS at validation time). */
export function isPrivateHost(hostname: string): boolean {
  const h = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (h === "localhost" || h === "host.docker.internal" || h === "::1") return true;
  if (isIP(h) !== 4) return false;
  const [a, b] = h.split(".").map(Number) as [number, number];
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

/** Hosts a frontier endpoint must never be: private, loopback, link-local (cloud metadata), 0.0.0.0/8, multicast/reserved, 198.18/15, *.localhost, and IPv6 ::/8-prefixed (unspecified, mapped, IPv4-compatible), NAT64, 6to4, link/site/unique-local and multicast. */
export function isNonPublicHost(hostname: string): boolean {
  if (isPrivateHost(hostname)) return true;
  const h = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (h.endsWith(".") || h.endsWith(".localhost")) return true;
  if (isIP(h) === 4) {
    const [a, b] = h.split(".").map(Number) as [number, number];
    return a === 0 || a >= 224 || (a === 169 && b === 254) || (a === 100 && b >= 64 && b <= 127) || (a === 198 && (b & 0xfe) === 18); // >= 224: multicast, reserved, broadcast
  }
  // "::" prefix = unspecified, mapped and IPv4-compatible; 64:ff9b: NAT64; 2002: 6to4; fe8-ff: link/site-local and multicast (ff); fc/fd unique-local
  return h.includes(":") && (h.startsWith("::") || /^(64:ff9b:|2002:|fe[89a-f]|f[cd]|ff)/.test(h));
}

const NUM = /^\d+(\.\d+)?$/;
const MAX_BUDGET_USD = 1_000_000;
/** The form that is stored and allowlisted: the WHATWG-normalised origin + path without a trailing slash, so validation and use see the same host. */
const normalizeUrl = (u: URL): string => u.origin + u.pathname.replace(/\/+$/, "");
/** normalizeUrl for a raw string; an unparsable value is returned unchanged. */
export const normalizeBaseUrl = (s: string): string => {
  try {
    return normalizeUrl(new URL(s));
  } catch {
    return s;
  }
};

const varName = (name: string, field: string): string => `AGENT_MODEL_${name.toUpperCase().replace(/-/g, "_")}_${field}`;

function price(env: NodeJS.ProcessEnv, v: string, required: boolean): number {
  const raw = env[v];
  if (raw === undefined || raw.trim() === "") {
    if (required) throw new Error(`${v} is required for a frontier model`);
    return 0;
  }
  const n = NUM.test(raw.trim()) ? Number(raw) : NaN;
  if (!Number.isFinite(n) || n < 0 || n > MAX_PRICE) throw new Error(`${v} must be a number from 0 to ${MAX_PRICE}`);
  return n;
}

function limit(env: NodeJS.ProcessEnv, v: string): number | null {
  const raw = env[v]?.trim();
  if (raw === undefined || raw === "") return null;
  const n = /^\d+$/.test(raw) ? Number(raw) : NaN;
  if (!Number.isSafeInteger(n) || n <= 0) throw new Error(`${v} must be a positive integer`);
  return n;
}

/** Returns an empty config when AGENT_MODELS is unset. Throws a clear Error naming the offending variable. */
export function parseEnvModels(env: NodeJS.ProcessEnv): EnvModelConfig {
  const names = (env.AGENT_MODELS ?? "").split(",").map((n) => n.trim()).filter((n) => n.length > 0);
  if (names.length > MAX_MODELS) throw new Error(`AGENT_MODELS lists more than ${MAX_MODELS} models`);
  const seen = new Set<string>();
  const models: EnvModel[] = names.map((name) => {
    if (!NAME.test(name)) throw new Error("AGENT_MODELS entries must match [a-z0-9_-] (max 32 characters)");
    const prefix = varName(name, "");
    if (seen.has(prefix)) throw new Error(`AGENT_MODELS lists ${name} twice (names that differ only by - and _ share variables)`);
    seen.add(prefix);
    const v = (field: string) => varName(name, field);
    const kind = env[v("KIND")];
    if (kind !== "frontier" && kind !== "local") throw new Error(`${v("KIND")} must be frontier or local`);

    const rawUrl = env[v("BASE_URL")] ?? "";
    let url: URL;
    try {
      url = new URL(rawUrl);
    } catch {
      throw new Error(`${v("BASE_URL")} must be a valid URL`);
    }
    if (url.username || url.password || url.search || url.hash) throw new Error(`${v("BASE_URL")} must not contain credentials, a query or a fragment`);
    if (kind === "frontier") {
      if (url.protocol !== "https:") throw new Error(`${v("BASE_URL")} must be https for a frontier model`);
      if (isNonPublicHost(url.hostname)) throw new Error(`${v("BASE_URL")} must be a public host for a frontier model (not loopback, private, link-local or mapped)`);
    }
    if (kind === "local") {
      if (url.protocol !== "http:" && url.protocol !== "https:") throw new Error(`${v("BASE_URL")} must be http or https`);
      if (!isPrivateHost(url.hostname)) throw new Error(`${v("BASE_URL")} must be a loopback or private-network host (127/8, 10/8, 172.16/12, 192.168/16, ::1, localhost, host.docker.internal) for a local model`);
    }

    const modelId = (env[v("MODEL")] ?? "").trim();
    if (modelId.length === 0 || modelId.length > 200) throw new Error(`${v("MODEL")} is required (max 200 characters)`);
    const key = env[v("API_KEY")] ?? "";
    if (key === "" && kind === "frontier") throw new Error(`${v("API_KEY")} is required for a frontier model`);
    // eslint-disable-next-line no-control-regex
    if (/[\u0000-\u001f\u007f\s]/.test(key)) throw new Error(`${v("API_KEY")} must not contain whitespace or control characters`);

    const m: EnvModel = {
      name,
      kind,
      baseUrl: normalizeUrl(url),
      model: modelId,
      apiKey: null,
      priceInUsdPerMtok: price(env, v("PRICE_IN_USD_PER_MTOK"), kind === "frontier"),
      priceOutUsdPerMtok: price(env, v("PRICE_OUT_USD_PER_MTOK"), kind === "frontier"),
      contextWindow: limit(env, v("CONTEXT_WINDOW")),
      maxOutputTokens: limit(env, v("MAX_OUTPUT_TOKENS")),
    };
    if (m.contextWindow !== null && m.maxOutputTokens !== null && m.maxOutputTokens >= m.contextWindow) throw new Error(`${v("MAX_OUTPUT_TOKENS")} must be below ${v("CONTEXT_WINDOW")}`);
    Object.defineProperty(m, "apiKey", { value: key === "" ? null : key, enumerable: false });
    return m;
  });

  const editorModel = env.ACHL_EDITOR_MODEL?.trim() || null;
  if (editorModel !== null && !names.includes(editorModel)) throw new Error("ACHL_EDITOR_MODEL must name one of AGENT_MODELS");
  let budgetUsd: number | null = null;
  const rawBudget = env.ACHL_BUDGET_USD;
  if (rawBudget !== undefined && rawBudget.trim() !== "") {
    budgetUsd = NUM.test(rawBudget.trim()) ? Number(rawBudget) : NaN;
    if (!Number.isFinite(budgetUsd) || budgetUsd > MAX_BUDGET_USD) throw new Error(`ACHL_BUDGET_USD must be a number from 0 to ${MAX_BUDGET_USD}`);
  }
  return { models, editorModel, budgetUsd };
}
