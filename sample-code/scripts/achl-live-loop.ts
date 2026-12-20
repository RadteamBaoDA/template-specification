// The live gate of [D] §12. Needs a RUNNING stack: OpenSandbox, the app (ACHL_ENABLED=1), the learner (compose profile `learn`),
// a provider with a qualified route, the editor role and a learning budget (Q-1). Run only when those are set:
//   npm run achl:live
// Prints one PASS/FAIL line per step and exits non-zero on the first failure. Never run in CI without those; an unmet
// precondition is reported as "blocked on Q-1", never as a pass.
//   npm run achl:live -- --model <name>   solver = that AGENT_MODELS model (its qualified, priced route in the database), editor = the editor role
//   (ACHL_EDITOR_MODEL). The app must already be running with the same AGENT_MODELS so the database holds the model. Exit 2 when something is missing.
//   npm run achl:live -- --local   seeds the scripted local provider (tests/scripted-provider.ts, no real model) as the qualified,
//   priced solver route, assigns it the editor role and sets a small learning budget, then runs every step. Local profile only.
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import type { DatabaseSync } from "node:sqlite";
import { loadSettings } from "../app/config.js";
import { normalizeBaseUrl } from "../app/env-models.js";
import { openAchlDb } from "../app/achl/db.js";
import { roleProvider } from "../app/achl/model-roles.js";
import { cellKey, qualifiedRoutes, seedCellIdentity } from "../app/achl/releases.js";
import { loadTemplates } from "../app/achl/suggest.js";
import { FAMILIES } from "../app/achl/templates.js";
import { findTriggers } from "../app/achl/triggers.js";
import { parseModelArgs, selectModels } from "./model-args.js";
import { approvedDevFixtures, client, postFixtureRun, waitSession, type Api } from "./achl-lib.js";

const DAY = 86_400_000;
export const LOCAL_PROVIDER_NAME = "ACHL local scripted provider";
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

export interface Step {
  n: number;
  name: string;
  run: () => Promise<string>;
  /** Runs (and is printed) when this step fails; the loop still stops. */
  onFail?: Step;
}

/** Runs the steps in order, prints a line per step, stops at the first failure. Returns the process exit code. */
export async function runSteps(steps: Step[], print: (line: string) => void = console.log): Promise<number> {
  for (const s of steps) {
    try {
      print(`PASS ${s.n} ${s.name}: ${await s.run()}`);
    } catch (e) {
      print(`FAIL ${s.n} ${s.name}: ${e instanceof Error ? e.message : "error"}`);
      if (s.onFail) await runSteps([s.onFail], print);
      return 1;
    }
  }
  return 0;
}

async function until<T>(what: string, ms: number, probe: () => T | undefined | null | false): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = probe();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timeout waiting for ${what}`);
    await sleep(5000);
  }
}

const one = <T>(db: DatabaseSync, sql: string, ...p: (string | number)[]): T | undefined => db.prepare(sql).get(...p) as T | undefined;

export const pricedRoutes = (db: DatabaseSync, only?: string) =>
  qualifiedRoutes(db).filter((r) => (!only || r.providerId === only) && one(db, "SELECT 1 AS x FROM achl_route_price WHERE scope = 'local' AND provider_id = ? AND route_revision = ?", r.providerId, r.revision));

/** `only` pins the loop to one provider (--local: the seeded scripted double, never a real route). */
export function buildSteps(db: DatabaseSync, api: Api, env: NodeJS.ProcessEnv = process.env, only?: string): Step[] {
  const settings = loadSettings(env);
  const started = Date.now();
  const office = loadTemplates(db).find((t) => t.family === "workbuddy_office")!;
  const route = pricedRoutes(db, only)[0]!; // the first priced qualified profile carries the loop
  const cell = cellKey(seedCellIdentity(office, { image: settings.achlImage, profile: route.profile }));
  const provider = route.providerId;
  const before = new Set((db.prepare("SELECT id FROM achl_study").all() as { id: string }[]).map((r) => r.id));
  let study = "";
  let release = "";
  let riskClass = "";

  const newStudy = () => (db.prepare("SELECT id FROM achl_study WHERE code = 'OFFICE_COVERAGE'").all() as { id: string }[]).find((r) => !before.has(r.id))?.id;

  const step8Reasons = ["study_create", "CANARY_ADMITTED", "EMERGENCY_ROLLBACK"];
  const s7: Step = {
    n: 7, name: "editor R2 candidate waits in review",
    run: async () => {
      const r = one<{ digest: string }>(db, "SELECT digest FROM achl_release WHERE study_id = ? AND risk_class = 'R2' AND status = 'review'", study);
      if (!r) throw new Error("no R2 candidate in review");
      return "R2 candidate in review";
    },
  };
  return [
    {
      n: 1, name: "one run per family reaches a receipt",
      run: async () => {
        for (const family of FAMILIES) {
          const fixture = approvedDevFixtures(db, family)[0];
          if (!fixture) throw new Error(`no approved dev fixture for ${family}`);
          const id = await postFixtureRun(api, db, fixture, provider, `live-${started}`);
          const status = await waitSession(api, id);
          if (!one(db, "SELECT 1 AS x FROM achl_receipt WHERE run_id = ?", id)) throw new Error(`${family}: session ${status}, no receipt`);
        }
        return `${FAMILIES.length} families`;
      },
    },
    {
      n: 2, name: "OFFICE_COVERAGE trigger seeded under the local profile",
      run: async () => {
        if (settings.thresholdProfile !== "local") throw new Error("ACHL_THRESHOLD_PROFILE must be local");
        const stable = one<{ d: string }>(db, "SELECT stable_digest AS d FROM achl_deployment WHERE cell = ?", cell)?.d;
        if (!stable) throw new Error("no stable release for the office cell");
        const day = new Date(Date.now() - DAY).toISOString().slice(0, 10);
        const ins = db.prepare("INSERT INTO achl_bucket(scope, cell, release_digest, cohort, origin, day, code, outcome, runs) VALUES ('local', ?, ?, 0, 'synthetic_traffic', ?, ?, ?, ?) ON CONFLICT DO NOTHING");
        ins.run(cell, stable, day, "NONE", "verified", 20);
        ins.run(cell, stable, day, "OFFICE_COVERAGE", "failed", 5);
        if (!findTriggers(db, "local", Date.now()).some((t) => t.code === "OFFICE_COVERAGE")) throw new Error("trigger not found");
        return "10/3/5% thresholds met";
      },
    },
    {
      n: 3, name: "a study is leased",
      run: async () => {
        study = await until("a study lease", 10 * 60_000, newStudy);
        return "study leased";
      },
    },
    {
      n: 4, name: "the cheap arm produces an R0 or R1 release", onFail: s7,
      run: async () => {
        release = await until("an R0/R1 release", 40 * 60_000, () => {
          const r = one<{ digest: string; risk_class: string }>(db, "SELECT digest, risk_class FROM achl_release WHERE study_id = ? AND risk_class IN ('R0', 'R1')", study);
          if (!r && ["done", "failed", "unreproduced"].includes(one<{ status: string }>(db, "SELECT status FROM achl_study WHERE id = ?", study)?.status ?? "")) throw new Error("study ended without an R0 or R1 release");
          if (r) riskClass = r.risk_class;
          return r?.digest;
        });
        return `${riskClass} release created`;
      },
    },
    {
      n: 5, name: "the canary starts automatically",
      run: async () => {
        await until("the canary", 10 * 60_000, () => one(db, "SELECT 1 AS x FROM achl_deployment WHERE cell = ? AND candidate_digest = ?", cell, release));
        return "candidate deployed at the first stage";
      },
    },
    {
      n: 6, name: "a forced rollback",
      run: async () => {
        const rev = one<{ revision: number }>(db, "SELECT revision FROM achl_deployment WHERE cell = ?", cell)!.revision;
        const r = await api("POST", `/api/achl/admin/cells/${cell}/rollback`, { expectedRevision: rev });
        if (r.status !== 200) throw new Error(`rollback refused (${r.status})`);
        if (one(db, "SELECT 1 AS x FROM achl_deployment WHERE cell = ? AND candidate_digest IS NOT NULL", cell)) throw new Error("candidate still deployed");
        return String(r.json?.outcome);
      },
    },
    {
      n: 8, name: "the audit shows every step",
      run: async () => {
        const a = await api("GET", "/api/achl/admin/audit?limit=500");
        if (a.status !== 200) throw new Error(`audit refused (${a.status})`);
        const seen = new Set((a.json as { reasons: string[] | null }[]).flatMap((r) => r.reasons ?? []));
        const missing = [...step8Reasons, ...(seen.has("DECISION_ELIGIBLE") || seen.has("DECISION_REVIEW") ? [] : ["DECISION_*"])].filter((x) => !seen.has(x));
        if (missing.length) throw new Error(`missing audit reasons: ${missing.join(", ")}`);
        return "lease, decision, canary and rollback audited";
      },
    },
    {
      n: 9, name: "every loop run names a registered provider; study spend is metered",
      run: async () => {
        // The proxy keeps no per-request log: a request is served only through a grant bound to a providers row (proxy.ts store.resolve),
        // and its usage becomes a charge. So: every run of this loop names an existing provider, and the study's spend is metered.
        const orphan = one<{ n: number }>(db, "SELECT COUNT(*) AS n FROM sessions s LEFT JOIN providers p ON p.id = s.provider_id WHERE s.created_at >= ? AND s.profile = 'achl' AND p.id IS NULL", started)!.n;
        if (orphan) throw new Error(`${orphan} runs name no providers row`);
        const charged = one<{ n: number }>(db, "SELECT COUNT(*) AS n FROM achl_charge WHERE study_id = ?", study)!.n;
        if (charged === 0) throw new Error("no metered model spend for the study");
        return `${charged} metered charges, all on registered providers`;
      },
    },
  ];
}

/** --local: the operator calls of README section 11 steps 2-3, against the scripted local provider. Idempotent; prints one SEED line each. */
export async function seedLocal(api: Api, env: NodeJS.ProcessEnv = process.env, print: (line: string) => void = console.log): Promise<string> {
  const url = env.ACHL_LOCAL_PROVIDER_URL || "http://127.0.0.1:8799/v1";
  const must = (what: string, r: { status: number; json: unknown }, ok: number[]) => {
    if (!ok.includes(r.status)) throw new Error(`${what} refused (${r.status}${r.json ? ` ${JSON.stringify(r.json).slice(0, 120)}` : ""})`);
  };
  const list = await api("GET", "/api/providers");
  must("list providers", list, [200]);
  let id = (list.json as { id: string; name: string; baseUrl?: string }[]).find((p) => p.name === LOCAL_PROVIDER_NAME && p.baseUrl !== undefined && normalizeBaseUrl(p.baseUrl) === normalizeBaseUrl(url))?.id;
  // Refuse before any write when the operator already has real config: --local must never drive a paid route or overwrite state.
  const routes = await api("GET", "/api/achl/admin/routes");
  must("list routes", routes, [200]);
  const real = (routes.json as { providerId: string; qualification: string }[]).filter((r) => ["live-qualified", "mocked", "mocked_ok"].includes(r.qualification) && r.providerId !== id);
  if (real.length) throw new Error(`a qualified route other than the scripted provider exists (${real.map((r) => r.providerId).join(", ")}); --local refuses to run next to real config (use a fresh stack: docker compose down -v)`);
  const limitUsd = Number(env.ACHL_LOCAL_BUDGET_USD || 1);
  const budget = await api("GET", "/api/achl/admin/budget");
  must("read budget", budget, [200]);
  const cur = (budget.json as { limitUsd: number | null }).limitUsd;
  if (cur !== null && cur !== limitUsd) throw new Error(`a learning budget of ${cur} USD is already set; --local refuses to overwrite it`);
  if (!id) {
    const made = await api("POST", "/api/providers", { name: LOCAL_PROVIDER_NAME, baseUrl: url, model: "scripted-model", apiKey: "sk-local-scripted-not-a-secret" });
    must(`create provider ${url} (is it in AGENT_TRUSTED_LOCAL_URLS?)`, made, [201]);
    id = made.json.id as string;
  }
  print(`SEED provider ${id} -> ${url}`);
  must("qualify route", await api("PUT", `/api/achl/admin/routes/${id}`, { qualified: true, inputUsdPerMtok: 3, outputUsdPerMtok: 15 }), [200]);
  print("SEED route qualified, priced 3/15 USD per Mtok");
  must("editor role", await api("PUT", "/api/achl/admin/roles/editor", { providerId: id }), [200]);
  print("SEED editor role assigned");
  must("budget", await api("PUT", "/api/achl/admin/budget", { limitUsd }), [200]);
  print(`SEED learning budget ${limitUsd} USD`);
  return id;
}

export async function main(env: NodeJS.ProcessEnv = process.env, argv: string[] = process.argv.slice(2)): Promise<number> {
  const settings = loadSettings(env);
  const local = argv.includes("--local");
  let pinned: string | undefined;
  let modelName: string | undefined;
  try {
    const picked = selectModels(settings.envModels, parseModelArgs(argv));
    if (picked.length > 1) throw new Error("achl:live runs one model; use --model <name>");
    modelName = picked[0]?.name;
  } catch (e) {
    console.error(e instanceof Error ? e.message : "invalid arguments");
    return 1;
  }
  if (modelName && local) {
    console.error("--model and --local are mutually exclusive");
    return 1;
  }
  // Check before opening: openAchlDb creates the file and the ACHL schema, which a BLOCKED run must not leave behind.
  if (!settings.achlEnabled || !existsSync(settings.dbPath)) {
    console.error(`BLOCKED on Q-1: missing ${!settings.achlEnabled ? "ACHL_ENABLED=1" : "the app database (start the app once)"}`);
    return 2;
  }
  if (local) {
    if (settings.thresholdProfile !== "local") {
      console.error("--local needs ACHL_THRESHOLD_PROFILE=local");
      return 1;
    }
    try {
      const dbr = openAchlDb(settings.dbPath);
      try {
        const role = one<{ name: string }>(dbr, "SELECT p.name AS name FROM achl_model_role m JOIN providers p ON p.id = m.provider_id WHERE m.scope = 'local' AND m.role = 'editor'");
        if (role && role.name !== LOCAL_PROVIDER_NAME) throw new Error(`the editor role is already assigned to "${role.name}"; --local refuses to overwrite it`);
      } finally {
        dbr.close();
      }
      pinned = await seedLocal(client(env), env);
    } catch (e) {
      console.error(`FAIL 0 seed --local: ${e instanceof Error ? e.message : "error"}`);
      return 1;
    }
  }
  const db = openAchlDb(settings.dbPath);
  try {
    const blocked: string[] = [];
    if (!settings.achlEnabled) blocked.push("ACHL_ENABLED=1");
    if (!settings.learnerToken) blocked.push("AGENT_LEARNER_TOKEN (learner service)");
    if (modelName) {
      pinned = one<{ id: string }>(db, "SELECT id FROM providers WHERE name = ? AND env_managed = 1", modelName)?.id;
      if (!pinned) blocked.push(`model ${modelName} in the database (start the app with AGENT_MODELS containing it)`);
    }
    if (pricedRoutes(db, pinned).length === 0 && !(modelName && !pinned)) blocked.push(`a priced provider with a qualified route${modelName ? ` for model ${modelName}` : ""} (PUT /api/achl/admin/routes/<id> with inputUsdPerMtok and outputUsdPerMtok)`);
    if (!roleProvider(db, "editor")) blocked.push("the editor role (Q-1)");
    else if (env.ACHL_EDITOR_MODEL && roleProvider(db, "editor") !== one<{ id: string }>(db, "SELECT id FROM providers WHERE name = ? AND env_managed = 1", env.ACHL_EDITOR_MODEL)?.id) blocked.push("the editor role to be ACHL_EDITOR_MODEL (restart the app with it set, or clear ACHL_EDITOR_MODEL)");
    if (!one(db, "SELECT 1 AS x FROM achl_budget WHERE scope = 'local'")) blocked.push("a learning budget (Q-1)");
    if (blocked.length) {
      console.error(`BLOCKED on Q-1: missing ${blocked.join("; ")}`);
      return 2;
    }
    return await runSteps(buildSteps(db, client(env), env, pinned));
  } finally {
    db.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) process.exit(await main());
