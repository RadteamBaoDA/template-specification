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
}

export interface EnvModelConfig {
  models: EnvModel[];
  editorModel: string | null;
  budgetUsd: number | null;
}

const NAME = /^[a-z0-9_-]{1,32}$/;
const MAX_MODELS = 8;
const MAX_PRICE = 10_000; // same cap as PUT /routes

/** Loopback, RFC 1918 and host.docker.internal; a bare IPv6 ::1. Hostnames are not resolved (no DNS at validation time). */
export function isPrivateHost(hostname: string): boolean {
  const h = hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (h === "localhost" || h === "host.docker.internal" || h === "::1") return true;
  if (isIP(h) !== 4) return false;
  const [a, b] = h.split(".").map(Number) as [number, number];
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
}

const varName = (name: string, field: string): string => `AGENT_MODEL_${name.toUpperCase().replace(/-/g, "_")}_${field}`;

function price(env: NodeJS.ProcessEnv, v: string, required: boolean): number {
  const raw = env[v];
  if (raw === undefined || raw.trim() === "") {
    if (required) throw new Error(`${v} is required for a frontier model`);
    return 0;
  }
  const n = Number(raw);
  if (!Number.isFinite(n) || n < 0 || n > MAX_PRICE) throw new Error(`${v} must be a number from 0 to ${MAX_PRICE}`);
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
    if (kind === "frontier" && url.protocol !== "https:") throw new Error(`${v("BASE_URL")} must be https for a frontier model`);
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
      baseUrl: rawUrl,
      model: modelId,
      apiKey: null,
      priceInUsdPerMtok: price(env, v("PRICE_IN_USD_PER_MTOK"), kind === "frontier"),
      priceOutUsdPerMtok: price(env, v("PRICE_OUT_USD_PER_MTOK"), kind === "frontier"),
    };
    Object.defineProperty(m, "apiKey", { value: key === "" ? null : key, enumerable: false });
    return m;
  });

  const editorModel = env.ACHL_EDITOR_MODEL?.trim() || null;
  if (editorModel !== null && !names.includes(editorModel)) throw new Error("ACHL_EDITOR_MODEL must name one of AGENT_MODELS");
  let budgetUsd: number | null = null;
  const rawBudget = env.ACHL_BUDGET_USD_PER_DAY;
  if (rawBudget !== undefined && rawBudget.trim() !== "") {
    budgetUsd = Number(rawBudget);
    if (!Number.isFinite(budgetUsd) || budgetUsd < 0) throw new Error("ACHL_BUDGET_USD_PER_DAY must be a number >= 0");
  }
  return { models, editorModel, budgetUsd };
}
