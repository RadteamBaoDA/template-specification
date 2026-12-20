// E2E launcher. Default mode uses explicit test doubles for the sandbox and the agent transport.
// --live-sandbox runs preflight first and never falls back to a double. A real model needs --plan [path] / --model <name> / --all-models (env models).
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULT_SANDBOX_IMAGE, loadSettings, proxyPortFor, sandboxClientConfig, type Settings } from "../app/config.js";
import { startServers } from "../app/main.js";
import type { CheckerSandbox } from "../app/achl/checker.js";
import { SEED_SCOPE } from "../app/achl/fixtures.js";
import { createSandboxClient, type SandboxClient } from "../app/sandbox.js";
import { openAchlDb } from "../app/achl/db.js";
import { seedBaselineReleases } from "../app/achl/releases.js";
import { GrantStore } from "../app/proxy.js";
import { ProviderStore } from "../app/store.js";
import type { EnvModel } from "../app/env-models.js";
import { client, waitSession } from "./achl-lib.js";
import { parseModelArgs, playwrightEnv, selectModels } from "./model-args.js";
import { existsSync, readFileSync } from "node:fs";
import { casePrompt, pairEvidence, parsePlanArg, planFor, playwrightStatuses, type Pair } from "./model-plan.js";
import { verifyEvidence, type SessionEvidence } from "./evidence.js";
import { runPreflight } from "./preflight.js";
import { scriptedSandbox, TEST_DOUBLE_LABEL } from "../tests/scripted-agent.js";
import { startScriptedProvider, type ScriptedProvider } from "../tests/scripted-provider.js";
import { END, ScriptedBridge, checkerOut, cleanScan, fakeSandbox } from "../tests/achl/scripted-bridge.js";

const ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));
// Non-routable fixture endpoint: allowlisted for the URL-change check, never contacted.
const EXTERNAL_FIXTURE_URL = "https://allowed.example.test/v1";
const LIVE_LABEL = "live OpenSandbox + Rust agent + scripted local provider";
// E2E_ACHL_SCRIPTED=1 (test double only): verified runs use a scripted bridge and checker, and the seeded provider is qualified for the learning route.
const VERIFIED_OUTPUT = { "report.md": "TOTAL: 1\n", "appendix.csv": "quarter,amount\nq1,1\ntotal,1\n" };
const VERIFIED_FILES = ["report.md", "appendix.csv"];
const VERIFIED_EXTRA_SCENARIO: [string, string] = ["Verified text: <b>x</b>", "completed"];

function freePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const probe = createServer();
    probe.once("error", reject);
    probe.listen(0, "127.0.0.1", () => {
      const { port } = probe.address() as { port: number };
      probe.close(() => resolvePort(port));
    });
  });
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function waitReady(baseUrl: string, token: string): Promise<void> {
  const deadline = Date.now() + 10_000;
  for (;;) {
    try {
      const res = await fetch(`${baseUrl}/api/providers`, { headers: { authorization: `Bearer ${token}` } });
      if (res.ok) return;
    } catch {
      // not listening yet
    }
    if (Date.now() > deadline) throw new Error("backend did not become ready");
    await sleep(100);
  }
}

// Checked before anything starts. AGENT_E2E_WEB_DIST only moves this check (the backend serves web/dist); it exists so the guard is testable.
function assertWebDist(): void {
  const webDist = process.env.AGENT_E2E_WEB_DIST ?? join(ROOT, "web", "dist");
  if (!existsSync(join(webDist, "index.html"))) throw new Error(`web/dist is missing (${webDist}); run npm --prefix web run build`);
}

function runPlaywright(env: NodeJS.ProcessEnv): Promise<number> {
  return new Promise((resolveCode, reject) => {
    const child = spawn(process.execPath, [join(ROOT, "web/node_modules/@playwright/test/cli.js"), "test", "--config", "playwright.config.ts"], {
      cwd: join(ROOT, "web"),
      env,
      stdio: "inherit",
      windowsHide: true,
    });
    child.once("error", reject);
    child.once("close", (code) => resolveCode(code ?? 1));
  });
}

/** Provider requests as counted by the Rust agent's adaptive.metrics events (one per session). */
function adaptiveRequests(store: ProviderStore, sessions: SessionEvidence[]): number {
  return sessions.reduce((total, session) => {
    const metric = store.readEvents(session.id, 0, 1000).find((e) => e.type === "adaptive.metrics");
    return total + ((metric?.data as { requests?: number } | undefined)?.requests ?? 0);
  }, 0);
}

/** Verified runs: exactly two (first run + follow-up), each completed, cleanup done, no sandbox left; the scripted sandbox (which owns create/destroy) holds none live. */
function verifyVerifiedRuns(runs: SessionEvidence[], liveSandboxes: number): string[] {
  const errors: string[] = [];
  if (runs.length !== 2) errors.push(`verified runs: expected 2, saw ${runs.length}`);
  for (const r of runs) {
    if (r.cleanup !== "done") errors.push(`${r.id}: verified run cleanup is ${r.cleanup}`);
    if (r.remainingSandboxes.length) errors.push(`${r.id}: verified run left sandboxes`);
    if (r.outcome !== "completed") errors.push(`${r.id}: verified run outcome is ${r.outcome}`);
  }
  if (liveSandboxes) errors.push(`test-double holds ${liveSandboxes} live sandboxes`);
  return errors;
}

// Live check: every finished run must reach cleanup done and leave no sandbox with its label.
async function verifyNoSandboxes(
  store: ProviderStore,
  sandbox: SandboxClient,
  baseUrl: string,
  token: string,
): Promise<SessionEvidence[]> {
  const list = (await (await fetch(`${baseUrl}/api/agent/sessions`, { headers: { authorization: `Bearer ${token}` } })).json()) as { id: string }[];
  const evidence: SessionEvidence[] = [];
  for (const { id } of list) {
    const deadline = Date.now() + 90_000;
    let remaining = await sandbox.findByRun(id);
    let record = store.getSession(id);
    while ((record?.cleanup !== "done" || remaining.length > 0) && Date.now() < deadline) {
      await sleep(1000);
      remaining = await sandbox.findByRun(id);
      record = store.getSession(id);
    }
    evidence.push({
      id,
      prompt: record?.prompt ?? "",
      status: record?.status ?? "unknown",
      outcome: record?.outcome ?? null,
      errorCode: record?.errorCode ?? null,
      cleanup: record?.cleanup ?? null,
      sandboxId: record?.sandboxId ?? null,
      remainingSandboxes: remaining,
    });
  }
  return evidence;
}

/**
 * The model plan against the live sandbox: ONE isolated instance seeded with every preset model. Smoke pairs are API runs on that
 * model's provider; family pairs run through the UI (Playwright model.spec.ts, output under outDir). Evidence per pair: completed,
 * cleanup done, no sandbox left, proxy usage > 0 (sessions mapped by providerId + prompt). Returns an error per pair (null = PASS);
 * errors never contain a key or URL.
 */
async function runPlan(models: EnvModel[], pairs: Pair[], outDir: string): Promise<Map<Pair, string | null>> {
  const res = new Map<Pair, string | null>();
  const dataDir = mkdtempSync(join(tmpdir(), "agent-e2e-model-"));
  let running: ReturnType<typeof startServers> | null = null;
  let reader: ProviderStore | null = null;
  const grants = new GrantStore();
  const fail = (err: string) => {
    for (const p of pairs) if (!res.has(p)) res.set(p, err);
    return res;
  };
  try {
    const token = randomBytes(32).toString("hex");
    const mgmtPort = await freePort();
    const settings = loadSettings({
      ...process.env,
      AGENT_OPERATOR_TOKEN: token,
      AGENT_MASTER_KEY_B64: randomBytes(32).toString("base64"),
      AGENT_DB_PATH: join(dataDir, "agent.sqlite"),
      AGENT_PROXY_PORT: String(proxyPortFor(process.env) ?? (await freePort())),
      AGENT_MGMT_PORT: String(mgmtPort),
      AGENT_MODELS: models.map((m) => m.name).join(","),
    });
    running = startServers(settings, grants, undefined, {});
    reader = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    const baseUrl = `http://127.0.0.1:${mgmtPort}`;
    await waitReady(baseUrl, token);
    const api = client({ AGENT_OPERATOR_TOKEN: token, ACHL_BASE_URL: baseUrl });
    const list = (await api("GET", "/api/providers")).json as { id: string; name: string }[];
    const ids = new Map(list.map((p) => [p.name, p.id]));
    for (const m of models) if (!ids.has(m.name)) return fail(`provider ${m.name} not seeded from env`);

    // Smoke pairs: one API run each ("Create hello.txt"), waited to the end; evidence is checked with the rest below.
    for (const p of pairs.filter((x) => x.case === "smoke")) {
      const started = await api("POST", "/api/agent/sessions", { providerId: ids.get(p.model), message: casePrompt("smoke") });
      if (started.status !== 202) res.set(p, `run refused (${started.status})`);
      else await waitSession(api, started.json.id as string, 10 * 60_000);
    }

    // Family pairs: Playwright loops the pair list (model name + case only, no secrets).
    const families = pairs.filter((x) => x.case !== "smoke");
    let statuses = new Map<string, boolean>();
    let code = 0;
    if (families.length) {
      mkdirSync(outDir, { recursive: true });
      const report = join(outDir, "playwright.json");
      code = await runPlaywright({
        ...playwrightEnv(process.env),
        BASE_URL: baseUrl,
        E2E_OPERATOR_TOKEN: token,
        E2E_RUN_MODE: "model",
        E2E_MODEL_PAIRS: JSON.stringify(families),
        E2E_JSON_REPORT: report,
        PLAYWRIGHT_HTML_REPORT: join(outDir, "playwright-html"),
      });
      try {
        statuses = playwrightStatuses(JSON.parse(readFileSync(report, "utf8")));
      } catch {
        // no readable report: every family pair fails below
      }
    }

    const sandbox = createSandboxClient(sandboxClientConfig(settings));
    const rd = reader;
    const sessions = (await verifyNoSandboxes(rd, sandbox, baseUrl, token)).map((e) => ({ ...e, providerId: rd.getSession(e.id)?.providerId ?? null }));
    const usage = (id: string) => {
      const u = grants.usage(id);
      return u.input + u.output;
    };
    for (const p of pairs) {
      if (res.has(p)) continue;
      if (p.case !== "smoke" && statuses.get(`${p.case} @ ${p.model}`) !== true) {
        res.set(p, statuses.size ? "UI case failed" : `model suite failed (playwright exit ${code})`);
        continue;
      }
      res.set(p, pairEvidence(p, ids.get(p.model)!, sessions, usage));
    }
    return res;
  } catch (e) {
    return fail(e instanceof Error ? e.message : "error");
  } finally {
    reader?.close();
    await running?.close().catch(() => undefined);
    rmSync(dataDir, { recursive: true, force: true });
  }
}

/** --live-sandbox with --plan | --model | --all-models. Prints PASS/FAIL per (case, model) and a summary; non-zero when any pair fails. */
async function runModels(models: EnvModel[], pairs: Pair[]): Promise<number> {
  assertWebDist();
  const pre = await runPreflight(process.env);
  for (const line of pre.lines) (pre.exitCode === 0 ? process.stdout : process.stderr).write(`${line}\n`);
  if (pre.exitCode !== 0) return 1;
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const dir = join(ROOT, "reports", `e2e-models-${stamp}`);
  const used = models.filter((m) => pairs.some((p) => p.model === m.name));
  const outcome = await runPlan(used, pairs, join(dir, "playwright"));
  const kind = new Map(models.map((m) => [m.name, m.kind]));
  const results = pairs.map((p) => ({ case: p.case, model: p.model, kind: kind.get(p.model)!, status: outcome.get(p) === null ? "PASS" : "FAIL", error: outcome.get(p) ?? null }));
  for (const r of results) console.log(`${r.status} ${r.case} @ ${r.model} (${r.kind})${r.error === null ? "" : `: ${r.error}`}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "results.json"), JSON.stringify(results, null, 2)); // case, model, kind, status, error only (never a URL or key)
  const bad = results.filter((r) => r.status === "FAIL");
  console.log(`summary: ${results.length - bad.length}/${results.length} passed${bad.length ? `; failed: ${bad.map((r) => `${r.case}@${r.model}`).join(", ")}` : ""}; evidence ${dir}`);
  return bad.length ? 1 : 0;
}

async function main(): Promise<number> {
  const argv = process.argv.slice(2);
  const modelArgs = parseModelArgs(argv);
  const planPath = parsePlanArg(argv);
  const modelRun = modelArgs.model !== null || modelArgs.allModels || planPath !== null;
  if (modelRun && !argv.includes("--live-sandbox")) throw new Error("--model / --all-models / --plan need --live-sandbox (a real model is never driven through the test doubles)");
  if (modelRun) {
    // The default modes never read AGENT_MODELS: their behaviour is unchanged.
    const cfg = loadSettings({ ...process.env, AGENT_OPERATOR_TOKEN: "x".repeat(32), AGENT_MASTER_KEY_B64: Buffer.alloc(32).toString("base64") }).envModels;
    if (modelArgs.model !== null) selectModels(cfg, modelArgs); // an unknown --model is refused with the AGENT_MODELS list
    const models = cfg?.models ?? [];
    if (models.length === 0) throw new Error("no models configured: set AGENT_MODELS (see .env.example)");
    return runModels(models, planFor(models, { ...modelArgs, planPath: planPath === null ? null : resolve(ROOT, planPath) })); // relative plan paths are from sample-code/
  }
  const live = process.argv.slice(2).includes("--live-sandbox");
  const achlScripted = process.env.E2E_ACHL_SCRIPTED === "1";
  if (live && achlScripted) throw new Error("E2E_ACHL_SCRIPTED is a test double and cannot be combined with --live-sandbox");
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const runDir = join(ROOT, "reports", `e2e-${stamp}`);
  assertWebDist();

  if (live) {
    // Preflight first: any failure stops here. Nothing below runs against a double in live mode.
    const pre = await runPreflight(process.env);
    for (const line of pre.lines) (pre.exitCode === 0 ? process.stdout : process.stderr).write(`${line}\n`);
    if (pre.exitCode !== 0) return 1;
  }

  mkdirSync(runDir, { recursive: true });
  let dataDir: string | null = null;
  let provider!: ScriptedProvider;
  let running: ReturnType<typeof startServers> | null = null;
  let reader: ProviderStore | null = null;
  let code = 1;
  const summary: Record<string, unknown> = { mode: live ? "live-sandbox" : "default", startedAt: new Date().toISOString() };
  try {
    dataDir = mkdtempSync(join(tmpdir(), "agent-e2e-"));
    provider = await startScriptedProvider();
    const providerUrl = provider.baseUrl;
    // The backend is always an isolated, per-run instance: its credentials are fresh and never the operator's real ones,
    // so Playwright traces and reports cannot contain them.
    const operatorToken = randomBytes(32).toString("hex");
    const masterKey = randomBytes(32);
    const proxyPort = proxyPortFor(process.env) ?? (await freePort());
    const mgmtPort = await freePort();
    const settings: Settings = live
      ? {
          ...loadSettings({
            ...process.env,
            AGENT_OPERATOR_TOKEN: operatorToken,
            AGENT_MASTER_KEY_B64: masterKey.toString("base64"),
            AGENT_DB_PATH: join(dataDir, "agent.sqlite"),
            AGENT_PROXY_PORT: String(proxyPort),
            AGENT_MGMT_PORT: String(mgmtPort),
            AGENT_MODELS: "", // the scripted live run never reads the operator's model env
          }),
          achlEnabled: false,
          learnerToken: null,
          allowedBaseUrls: [EXTERNAL_FIXTURE_URL],
          trustedLocalUrls: [providerUrl],
          envModels: undefined, // the scripted live run never loads AGENT_MODELS (only --model / --all-models do)
        }
      : {
          operatorToken,
          masterKey,
          dbPath: join(dataDir, "agent.sqlite"),
          allowedBaseUrls: [EXTERNAL_FIXTURE_URL],
          trustedLocalUrls: [providerUrl],
          proxyHost: "127.0.0.1",
          proxyPort,
          mgmtPort,
          mgmtProbeExtra: [],
          proxyPublicUrl: `http://127.0.0.1:${proxyPort}/v1`,
          // Unused by the test double; present so the shape matches loadSettings.
          openSandboxDomain: "127.0.0.1:1",
          openSandboxProtocol: "http",
          sandboxImage: DEFAULT_SANDBOX_IMAGE,
          achlEnabled: achlScripted,
          learnerPort: 0,
          learnerToken: null,
          thresholdProfile: "local",
          achlImage: "agent-sample-achl:local",
          checkerImage: "agent-sample-checker:local",
          dataDir,
        };
    const runtimeLabel = live ? LIVE_LABEL : TEST_DOUBLE_LABEL;
    summary.runtime = runtimeLabel;
    console.log(`runtime: ${runtimeLabel}`);
    console.log("provider: scripted local OpenAI-compatible server (no external model)");
    console.log(`evidence: ${runDir}`);

    const scripted = scriptedSandbox();
    const verifier = live ? createSandboxClient(sandboxClientConfig(settings)) : scripted;
    // The built UI is served by the management listener, same origin as the API (createApp mounts web/dist).
    const achlFake = fakeSandbox();
    const verifiedDeps = achlScripted
      ? {
          // Verified runs provision through the fake (it only records files); create, destroy and findByRun stay with the scripted sandbox,
          // so verifyNoSandboxes sees verified sandboxes and the launcher checks their cleanup below.
          sandbox: { ...scripted, provisionAchl: achlFake.provisionAchl },
          checker: { run: async (input) => checkerOut(Object.fromEntries(input.requiredChecks.map((c) => [c, "pass" as const])), { scan: cleanScan(VERIFIED_FILES) }) } satisfies CheckerSandbox,
          bridgeFactory: () => new ScriptedBridge([{ lines: [END], files: VERIFIED_OUTPUT }]),
        }
      : {};
    running = startServers(settings, undefined, undefined, live ? {} : { sandbox: scripted, socketFactory: scripted.socketFactory, ...verifiedDeps });
    reader = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    const baseUrl = `http://127.0.0.1:${mgmtPort}`;

    await waitReady(baseUrl, settings.operatorToken);
    const seed = await fetch(`${baseUrl}/api/providers`, {
      method: "POST",
      headers: { authorization: `Bearer ${settings.operatorToken}`, "content-type": "application/json" },
      body: JSON.stringify({ name: "Scripted local provider", baseUrl: providerUrl, model: "scripted-model", apiKey: "sk-synthetic-e2e-key" }),
    });
    if (seed.status !== 201) throw new Error(`provider seed failed: ${seed.status}`);
    if (achlScripted) {
      // Test double: the seeded provider is the qualified solver for the learning route (what a live qualification would record).
      const providerId = ((await seed.json()) as { id: string }).id;
      const achlDb = openAchlDb(settings.dbPath);
      try {
        achlDb.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(providerId);
        seedBaselineReleases(achlDb, settings.dataDir, { image: settings.achlImage, thresholdProfile: settings.thresholdProfile }); // the qualified profile's cells
      } finally {
        achlDb.close();
      }
    }

    const reportJson = join(runDir, "playwright.json");
    code = await runPlaywright({
      ...playwrightEnv(process.env),
      BASE_URL: baseUrl,
      E2E_OPERATOR_TOKEN: settings.operatorToken,
      E2E_ALLOWED_URL: EXTERNAL_FIXTURE_URL,
      E2E_PROVIDER_URL: providerUrl,
      E2E_RUN_MODE: live ? "live" : "test-double",
      E2E_JSON_REPORT: reportJson,
      PLAYWRIGHT_HTML_REPORT: join(runDir, "playwright-html"),
    });
    summary.playwrightExitCode = code;
    summary.playwrightJson = reportJson;
    summary.playwrightHtml = join(runDir, "playwright-html");
    const sessions = await verifyNoSandboxes(reader, verifier, baseUrl, settings.operatorToken);
    const requests = provider.requests();
    summary.providerRequests = requests;
    summary.requestSource = "scripted server";
    summary.sessions = sessions;
    const leftover = sessions.reduce((n, s) => n + s.remainingSandboxes.length, 0);
    summary.remainingSandboxes = leftover;
    summary.cleanupVerified = live ? "OpenSandbox findByRun per session label" : "test-double label map";
    // Verified runs are checked here (cleanup, sandboxes, outcome) and by the feedback counter below; the chat scenarios cover the rest.
    const achlIds = new Set(sessions.filter((s) => reader?.getSession(s.id)?.profile === "achl").map((s) => s.id));
    const failures = verifyEvidence(
      sessions.filter((s) => !achlIds.has(s.id)),
      requests,
      live,
      false,
      achlScripted ? [VERIFIED_EXTRA_SCENARIO] : [],
    );
    if (achlScripted) {
      failures.push(...verifyVerifiedRuns(sessions.filter((s) => achlIds.has(s.id)), live ? 0 : scripted.live().length));
      // Thumbs-down with missing_part must reach the daily feedback counter and nothing else (the card and receipts are unchanged).
      const achlDb = openAchlDb(settings.dbPath);
      try {
        const rows = achlDb.prepare("SELECT vote, reason, SUM(n) AS n FROM achl_feedback_daily WHERE scope = ? GROUP BY vote, reason").all(SEED_SCOPE) as { vote: string; reason: string; n: number }[];
        summary.achlFeedback = rows;
        if (!rows.some((r) => r.vote === "down" && r.reason === "missing_part" && Number(r.n) === 1)) failures.push("feedback counter missing for down/missing_part");
      } finally {
        achlDb.close();
      }
    }
    summary.failures = failures;
    if (failures.length) {
      console.error("E2E evidence failed", failures);
      code = code || 1;
    }
    summary.passed = code === 0;
    if (!live) summary.testDoubleSandboxesLive = scripted.live().length;
  } finally {
    summary.finishedAt = new Date().toISOString();
    try {
      writeFileSync(join(runDir, "summary.json"), JSON.stringify(summary, null, 2));
    } catch {
      console.error("Could not save E2E evidence");
      code = 1;
    }
    reader?.close();
    await running?.close().catch(() => undefined);
    await provider?.close().catch(() => undefined);
    if (dataDir) rmSync(dataDir, { recursive: true, force: true });
  }
  return code;
}

main().then(
  (code) => {
    process.exitCode = code;
  },
  (err: unknown) => {
    process.stderr.write(`e2e failed: ${(err as Error).message}\n`);
    process.exitCode = 1;
  },
);
