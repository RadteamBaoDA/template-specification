// Case -> model plan for the real-model e2e. Pure: no network, no I/O except readPlan. Errors name the case/selector, never a URL or key.
import { readFileSync } from "node:fs";
import type { EnvModel } from "../app/env-models.js";
import { modelCases } from "../tests/model-cases.js";

export type Plan = Record<string, string[]>;
export interface Pair {
  case: string;
  model: string;
}

export const DEFAULT_PLAN_PATH = "e2e/model-plan.json";
export const CASES = ["smoke", ...modelCases.map((c) => c.family)];
export const DEFAULT_PLAN: Plan = Object.fromEntries(CASES.map((c) => [c, ["*"]]));

/** `--plan [path]`: null when absent, the default path when no value follows. */
export function parsePlanArg(argv: string[]): string | null {
  const i = argv.findIndex((a) => a === "--plan" || a.startsWith("--plan="));
  if (i < 0) return null;
  const a = argv[i]!;
  const v = a === "--plan" ? argv[i + 1] : a.slice("--plan=".length);
  return v && !v.startsWith("--") ? v : DEFAULT_PLAN_PATH;
}

export function readPlan(path: string): Plan {
  let raw: unknown;
  try {
    raw = JSON.parse(readFileSync(path, "utf8"));
  } catch {
    throw new Error(`plan file ${path} is missing or not valid JSON`);
  }
  return raw as Plan;
}

const matches = (sel: string, m: EnvModel): boolean => sel === "*" || sel === m.name || (sel.endsWith(":*") && sel.slice(0, -2) === m.kind);

/** Validates the plan against the preset models and expands it to (case, model) pairs: plan case order, then AGENT_MODELS order. */
export function buildPairs(plan: Plan, models: EnvModel[]): Pair[] {
  if (typeof plan !== "object" || plan === null || Array.isArray(plan)) throw new Error("plan must be a JSON object {case: [selector, ...]}");
  const names = new Set(models.map((m) => m.name));
  const pairs: Pair[] = [];
  for (const [c, sels] of Object.entries(plan)) {
    if (!CASES.includes(c)) throw new Error(`plan: unknown case ${c}; cases are ${CASES.join(", ")}`);
    if (!Array.isArray(sels) || sels.length === 0 || sels.some((s) => typeof s !== "string")) throw new Error(`plan: case ${c} needs a non-empty list of selectors`);
    for (const s of sels) {
      if (!/^(\*|frontier:\*|local:\*)$/.test(s) && !names.has(s)) throw new Error(`plan: case ${c}: unknown model or selector ${s}; models: ${[...names].join(", ")}`);
    }
    const hit = models.filter((m) => sels.some((s) => matches(s, m)));
    if (hit.length === 0) throw new Error(`plan: case ${c}: selectors ${sels.join(", ")} match no preset model`);
    for (const m of hit) pairs.push({ case: c, model: m.name });
  }
  return pairs;
}

/** `--model x` keeps only that model's pairs; `--all-models` is the default plan (the file is ignored, so the two are exclusive). */
export function planFor(models: EnvModel[], opts: { model: string | null; allModels: boolean; planPath: string | null }): Pair[] {
  if (opts.allModels && opts.planPath !== null) throw new Error("--all-models and --plan are mutually exclusive");
  const plan = opts.allModels || opts.planPath === null ? DEFAULT_PLAN : readPlan(opts.planPath);
  const pairs = buildPairs(plan, models);
  const kept = opts.model === null ? pairs : pairs.filter((p) => p.model === opts.model);
  if (kept.length === 0) throw new Error(`plan has no case for model ${opts.model}`);
  return kept;
}

export interface PairSession {
  id: string;
  providerId: string | null;
  prompt: string;
  status: string;
  outcome: string | null;
  cleanup: string | null;
  remainingSandboxes: string[];
}

export const SMOKE_PROMPT = "Create hello.txt";
export const casePrompt = (c: string): string => (c === "smoke" ? SMOKE_PROMPT : modelCases.find((x) => x.family === c)!.prompt);

/** Error text for one pair, or null. The session is found by providerId + prompt; usage is the proxy's token count for that session. */
export function pairEvidence(pair: Pair, providerId: string, sessions: PairSession[], usage: (id: string) => number): string | null {
  const s = sessions.find((x) => x.providerId === providerId && x.prompt === casePrompt(pair.case));
  if (!s) return "no session recorded";
  if (s.status !== "completed" || s.outcome !== "completed") return `run ${s.status}`;
  if (s.cleanup !== "done" || s.remainingSandboxes.length) return "cleanup unconfirmed";
  if (!(usage(s.id) > 0)) return "no model call recorded by the proxy";
  return null;
}

/** title -> passed, from a Playwright JSON report. */
export function playwrightStatuses(report: unknown): Map<string, boolean> {
  const out = new Map<string, boolean>();
  const walk = (suite: { specs?: { title: string; ok: boolean }[]; suites?: unknown[] }): void => {
    for (const sp of suite.specs ?? []) out.set(sp.title, sp.ok);
    for (const s of suite.suites ?? []) walk(s as typeof suite);
  };
  walk(report as { suites?: unknown[] });
  return out;
}
