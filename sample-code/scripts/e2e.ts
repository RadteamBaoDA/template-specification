// E2E launcher. Default mode uses explicit test doubles for the sandbox and the agent transport.
// --live-sandbox runs preflight first and never falls back to a double. Local model calls require explicit opt-in.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULT_SANDBOX_IMAGE, loadSettings, proxyPortFor, sandboxClientConfig, type Settings } from "../app/config.js";
import { startServers } from "../app/main.js";
import { createSandboxClient, type SandboxClient } from "../app/sandbox.js";
import { ProviderStore } from "../app/store.js";
import { existsSync } from "node:fs";
import { verifyEvidence, type SessionEvidence } from "./evidence.js";
import { runPreflight } from "./preflight.js";
import { scriptedSandbox, TEST_DOUBLE_LABEL } from "../tests/scripted-agent.js";
import { startScriptedProvider, type ScriptedProvider } from "../tests/scripted-provider.js";

const ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));
// Non-routable fixture endpoint: allowlisted for the URL-change check, never contacted.
const EXTERNAL_FIXTURE_URL = "https://allowed.example.test/v1";
const LIVE_LABEL = "live OpenSandbox + Rust agent + scripted local provider";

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

async function main(): Promise<number> {
  const live = process.argv.slice(2).includes("--live-sandbox");
  const localModel = process.env.AGENT_E2E_LOCAL_MODEL;
  if (localModel && !live) throw new Error("Local model tests require --live-sandbox");
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const runDir = join(ROOT, "reports", `e2e-${stamp}`);
  // Checked before anything starts. AGENT_E2E_WEB_DIST only moves this check (the backend serves web/dist); it exists so the guard is testable.
  const webDist = process.env.AGENT_E2E_WEB_DIST ?? join(ROOT, "web", "dist");
  if (!existsSync(join(webDist, "index.html"))) throw new Error(`web/dist is missing (${webDist}); run npm --prefix web run build`);

  if (live) {
    // Preflight first: any failure stops here. Nothing below runs against a double in live mode.
    const pre = await runPreflight(process.env);
    for (const line of pre.lines) (pre.exitCode === 0 ? process.stdout : process.stderr).write(`${line}\n`);
    if (pre.exitCode !== 0) return 1;
  }

  mkdirSync(runDir, { recursive: true });
  let dataDir: string | null = null;
  let provider: ScriptedProvider | null = null;
  let running: ReturnType<typeof startServers> | null = null;
  let reader: ProviderStore | null = null;
  let code = 1;
  const summary: Record<string, unknown> = { mode: live ? "live-sandbox" : "default", startedAt: new Date().toISOString() };
  try {
    dataDir = mkdtempSync(join(tmpdir(), "agent-e2e-"));
    if (!localModel) provider = await startScriptedProvider();
    const providerUrl = provider?.baseUrl ?? "http://host.docker.internal:1234/v1";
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
          }),
          allowedBaseUrls: [EXTERNAL_FIXTURE_URL],
          trustedLocalUrls: [providerUrl],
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
        };
    const runtimeLabel = localModel ? "live OpenSandbox + Rust agent + LM Studio" : live ? LIVE_LABEL : TEST_DOUBLE_LABEL;
    if (localModel) summary.model = localModel;
    summary.runtime = runtimeLabel;
    console.log(`runtime: ${runtimeLabel}`);
    console.log(localModel ? "provider: LM Studio" : "provider: scripted local OpenAI-compatible server (no external model)");
    console.log(`evidence: ${runDir}`);

    const scripted = scriptedSandbox();
    const verifier = live ? createSandboxClient(sandboxClientConfig(settings)) : scripted;
    // The built UI is served by the management listener, same origin as the API (createApp mounts web/dist).
    running = startServers(settings, undefined, undefined, live ? {} : { sandbox: scripted, socketFactory: scripted.socketFactory });
    reader = new ProviderStore(settings.dbPath, settings.masterKey, settings);
    const baseUrl = `http://127.0.0.1:${mgmtPort}`;

    await waitReady(baseUrl, settings.operatorToken);
    const seed = await fetch(`${baseUrl}/api/providers`, {
      method: "POST",
      headers: { authorization: `Bearer ${settings.operatorToken}`, "content-type": "application/json" },
      body: JSON.stringify(localModel
        ? { name: "LM Studio", baseUrl: providerUrl, model: localModel, apiKey: null }
        : { name: "Scripted local provider", baseUrl: providerUrl, model: "scripted-model", apiKey: "sk-synthetic-e2e-key" }),
    });
    if (seed.status !== 201) throw new Error(`provider seed failed: ${seed.status}`);

    const reportJson = join(runDir, "playwright.json");
    code = await runPlaywright({
      ...process.env,
      BASE_URL: baseUrl,
      E2E_OPERATOR_TOKEN: settings.operatorToken,
      E2E_ALLOWED_URL: EXTERNAL_FIXTURE_URL,
      E2E_PROVIDER_URL: providerUrl,
      E2E_RUN_MODE: localModel ? "model" : live ? "live" : "test-double",
      E2E_JSON_REPORT: reportJson,
      PLAYWRIGHT_HTML_REPORT: join(runDir, "playwright-html"),
    });
    summary.playwrightExitCode = code;
    summary.playwrightJson = reportJson;
    summary.playwrightHtml = join(runDir, "playwright-html");
    const sessions = await verifyNoSandboxes(reader, verifier, baseUrl, settings.operatorToken);
    const requests = provider?.requests() ?? sessions.reduce((total, session) => {
      const metric = reader!.readEvents(session.id, 0, 1000).find(e => e.type === "adaptive.metrics");
      const count = (metric?.data as {requests?: number} | undefined)?.requests;
      return total + (count ?? 0);
    }, 0);
    summary.providerRequests = requests;
    summary.requestSource = provider ? "scripted server" : "Rust adaptive metrics";
    summary.sessions = sessions;
    const leftover = sessions.reduce((n, s) => n + s.remainingSandboxes.length, 0);
    summary.remainingSandboxes = leftover;
    summary.cleanupVerified = live ? "OpenSandbox findByRun per session label" : "test-double label map";
    const failures = verifyEvidence(sessions, requests, live, !!localModel);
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
