// `--model <name>` / `--all-models` for scripts/e2e.ts and scripts/achl-live-loop.ts. Pure: no network, no I/O.
import type { EnvModel, EnvModelConfig } from "../app/env-models.js";

export interface ModelArgs {
  model: string | null;
  allModels: boolean;
}

export function parseModelArgs(argv: string[]): ModelArgs {
  let model: string | null = null;
  let allModels = false;
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i]!;
    if (a === "--all-models") allModels = true;
    else if (a === "--model" || a.startsWith("--model=")) {
      const v = a === "--model" ? argv[++i] : a.slice("--model=".length);
      if (!v || v.startsWith("--")) throw new Error("--model needs a model name (one of AGENT_MODELS)");
      if (model !== null) throw new Error("--model given twice");
      model = v;
    } else if (a.startsWith("--model") || a.startsWith("--all-model")) throw new Error(`unknown option ${a.split("=")[0]} (use --model <name> or --all-models)`);
  }
  if (model !== null && allModels) throw new Error("--model and --all-models are mutually exclusive");
  return { model, allModels };
}

/** The env models a run covers, in AGENT_MODELS order. Empty array when neither flag is given. */
export function selectModels(cfg: EnvModelConfig | undefined, args: ModelArgs): EnvModel[] {
  if (args.model === null && !args.allModels) return [];
  const all = cfg?.models ?? [];
  if (all.length === 0) throw new Error("no models configured: set AGENT_MODELS (see .env.example)");
  if (args.allModels) return all;
  const m = all.find((x) => x.name === args.model);
  if (!m) throw new Error(`unknown model ${args.model}; AGENT_MODELS has: ${all.map((x) => x.name).join(", ")}`);
  return [m];
}

/** Env for the Playwright child of the scripted live run: no operator credentials or model keys (its backend uses fresh ones). */
export function playwrightEnv(env: NodeJS.ProcessEnv): NodeJS.ProcessEnv {
  const out = { ...env };
  for (const k of Object.keys(out)) if (/^AGENT_MODEL_.*_API_KEY$/.test(k) || ["AGENT_MASTER_KEY_B64", "AGENT_OPERATOR_TOKEN", "AGENT_LEARNER_TOKEN"].includes(k)) delete out[k];
  return out;
}
