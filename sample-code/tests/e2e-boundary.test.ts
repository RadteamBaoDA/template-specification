import { spawn } from "node:child_process";
import { createServer } from "node:net";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const ROOT = join(import.meta.dirname, "..");

// A port that refuses connections: bind, read the number, close.
function closedPort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const probe = createServer();
    probe.once("error", reject);
    probe.listen(0, "127.0.0.1", () => {
      const { port } = probe.address() as { port: number };
      probe.close(() => resolve(port));
    });
  });
}

// Kills the whole tree: the launcher runs through a shell, and a hung launcher must not outlive the test.
function killTree(pid: number | undefined): void {
  if (pid === undefined) return;
  if (process.platform === "win32") spawn("taskkill", ["/pid", String(pid), "/T", "/F"], { windowsHide: true });
  else process.kill(pid, "SIGKILL");
}

function runLauncher(args: string[], env: NodeJS.ProcessEnv, limitMs = 90_000): Promise<{ exitCode: number | null; stdout: string; stderr: string; timedOut: boolean }> {
  return new Promise((resolve, reject) => {
    const child = spawn("npx", ["tsx", "scripts/e2e.ts", ...args], {
      cwd: ROOT,
      env: { ...process.env, ...env },
      shell: true,
      windowsHide: true,
    });
    let stdout = "";
    let stderr = "";
    let timedOut = false;
    const guard = setTimeout(() => {
      timedOut = true;
      killTree(child.pid);
    }, limitMs);
    child.stdout.on("data", (d) => (stdout += String(d)));
    child.stderr.on("data", (d) => (stderr += String(d)));
    child.once("error", reject);
    child.once("close", (exitCode) => {
      clearTimeout(guard);
      resolve({ exitCode, stdout, stderr, timedOut });
    });
  });
}

describe("live-sandbox launcher boundary", () => {
  it("fails preflight without falling back to a mock", async () => {
    const port = await closedPort();
    const dist = mkdtempSync(join(tmpdir(), "e2e-dist-"));
    writeFileSync(join(dist, "index.html"), "<!doctype html>");
    let result;
    try {
      result = await runLauncher(["--live-sandbox"], {
        OPEN_SANDBOX_DOMAIN: `127.0.0.1:${port}`,
        OPEN_SANDBOX_API_KEY: "",
        AGENT_E2E_WEB_DIST: dist,
      });
    } finally {
      rmSync(dist, { recursive: true, force: true });
    }
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr).toMatch(/preflight/i);
    expect(result.stdout).not.toMatch(/mock started/i);
    expect(result.stderr).not.toMatch(/mock started/i);
    expect(result.stdout).not.toMatch(/test-double/i);
    expect(result.stderr).not.toMatch(/test-double/i);
  }, 120_000);

  it("fails fast naming web/dist when the UI build is missing, without hanging", async () => {
    const missing = join(tmpdir(), `e2e-no-dist-${Date.now()}`);
    for (const args of [[], ["--live-sandbox"]]) {
      const result = await runLauncher(args, { AGENT_E2E_WEB_DIST: missing }, 30_000);
      expect(result.timedOut).toBe(false);
      expect(result.exitCode).not.toBe(0);
      expect(result.stderr).toMatch(/dist/i);
    }
  }, 90_000);

  it("AGENT_E2E_LOCAL_MODEL is gone: the default mode ignores it", async () => {
    const missing = join(tmpdir(), `e2e-no-dist-${Date.now()}`);
    const result = await runLauncher([], { AGENT_E2E_LOCAL_MODEL: "x", AGENT_E2E_WEB_DIST: missing }, 30_000);
    expect(result.stderr).toMatch(/dist/i);
    expect(result.stderr).not.toMatch(/local model/i);
  }, 60_000);

  it("--model needs --live-sandbox, and an unknown model is refused before anything starts", async () => {
    const env = {
      AGENT_MODELS: "local",
      AGENT_MODEL_LOCAL_KIND: "local",
      AGENT_MODEL_LOCAL_BASE_URL: "http://127.0.0.1:9/v1",
      AGENT_MODEL_LOCAL_MODEL: "m",
    };
    const noLive = await runLauncher(["--model", "local"], env, 30_000);
    expect(noLive.exitCode).not.toBe(0);
    expect(noLive.stderr).toMatch(/--live-sandbox/);
    const unknown = await runLauncher(["--live-sandbox", "--model", "nope"], env, 30_000);
    expect(unknown.exitCode).not.toBe(0);
    expect(unknown.stderr).toMatch(/unknown model nope.*local/);
    expect(unknown.stdout).not.toMatch(/preflight/i);
  }, 90_000);
});
