import { spawn } from "node:child_process";
import { createServer } from "node:net";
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

function runLauncher(args: string[], env: NodeJS.ProcessEnv): Promise<{ exitCode: number | null; stdout: string; stderr: string }> {
  return new Promise((resolve, reject) => {
    const child = spawn("npx", ["tsx", "scripts/e2e.ts", ...args], {
      cwd: ROOT,
      env: { ...process.env, ...env },
      shell: true,
      windowsHide: true,
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (d) => (stdout += String(d)));
    child.stderr.on("data", (d) => (stderr += String(d)));
    child.once("error", reject);
    child.once("close", (exitCode) => resolve({ exitCode, stdout, stderr }));
  });
}

describe("live-sandbox launcher boundary", () => {
  it("fails preflight without falling back to a mock", async () => {
    const port = await closedPort();
    const result = await runLauncher(["--live-sandbox"], {
      OPEN_SANDBOX_DOMAIN: `127.0.0.1:${port}`,
      OPEN_SANDBOX_API_KEY: "",
    });
    expect(result.exitCode).not.toBe(0);
    expect(result.stderr).toMatch(/preflight/i);
    expect(result.stdout).not.toMatch(/mock started/i);
    expect(result.stderr).not.toMatch(/mock started/i);
  }, 120_000);
});
