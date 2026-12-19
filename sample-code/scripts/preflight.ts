import { execFile } from "node:child_process";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { DEFAULT_SANDBOX_IMAGE, resolveOpenSandbox } from "../app/config.js";
import { createRealSdk } from "../app/sandbox.js";

const run = promisify(execFile);

export interface PreflightDeps {
  listSandboxes(): Promise<void>;
  dockerInfo(): Promise<void>;
  imageInspect(image: string): Promise<void>;
  opensslVersion(): Promise<void>;
}

export interface PreflightResult {
  exitCode: 0 | 1;
  lines: string[];
}

export function defaultDeps(env: NodeJS.ProcessEnv): PreflightDeps {
  const sdk = () => {
    const { domain, apiKey, protocol } = resolveOpenSandbox(env);
    return createRealSdk({ domain, apiKey, protocol });
  };
  return {
    listSandboxes: () => sdk().ping(),
    dockerInfo: async () => void (await run("docker", ["info"], { timeout: 30_000 })),
    imageInspect: async (image) => void (await run("docker", ["image", "inspect", image], { timeout: 30_000 })),
    opensslVersion: async () => void (await run("openssl", ["version"], { timeout: 10_000 })),
  };
}

// Names variables only; never echoes values.
function checkEnv(env: NodeJS.ProcessEnv): string | null {
  if ((env.AGENT_OPERATOR_TOKEN ?? "").length < 32) return "AGENT_OPERATOR_TOKEN (at least 32 characters)";
  if (Buffer.from(env.AGENT_MASTER_KEY_B64 ?? "", "base64").length !== 32) return "AGENT_MASTER_KEY_B64 (32 bytes)";
  if (!(env.AGENT_PROVIDER_ALLOWLIST ?? "").trim()) return "AGENT_PROVIDER_ALLOWLIST";
  if (!(env.AGENT_PROXY_PUBLIC_URL ?? "").trim()) return "AGENT_PROXY_PUBLIC_URL";
  return null;
}

// Runs checks in order and stops at the first failure. Never starts services as a fallback.
export async function runPreflight(env: NodeJS.ProcessEnv, deps: PreflightDeps = defaultDeps(env)): Promise<PreflightResult> {
  const image = env.AGENT_SANDBOX_IMAGE || DEFAULT_SANDBOX_IMAGE;
  const checks: [string, () => Promise<unknown>][] = [
    ["opensandbox", () => deps.listSandboxes()],
    ["docker", () => deps.dockerInfo()],
    [`image ${image}`, () => deps.imageInspect(image)],
    ["openssl", () => deps.opensslVersion()],
    ["env", async () => {
      const missing = checkEnv(env);
      if (missing) throw new Error(`missing or invalid ${missing}`);
    }],
  ];
  const lines: string[] = [];
  for (const [name, check] of checks) {
    try {
      await check();
      lines.push(`ok ${name}`);
    } catch (e) {
      lines.push(`preflight failed: ${name}: ${(e as Error).message.split("\n")[0]}`);
      return { exitCode: 1, lines };
    }
  }
  return { exitCode: 0, lines };
}

async function main(): Promise<void> {
  const result = await runPreflight(process.env);
  for (const line of result.lines) (result.exitCode === 0 ? process.stdout : process.stderr).write(`${line}\n`);
  process.exitCode = result.exitCode;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((e: unknown) => {
    process.stderr.write(`preflight failed: startup: ${(e as Error).message}\n`);
    process.exitCode = 1;
  });
}
