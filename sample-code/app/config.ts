import { dirname } from "node:path";
import { parseEnvModels, type EnvModelConfig } from "./env-models.js";
import { splitHostPort } from "./sandbox.js";

export interface Settings {
  operatorToken: string;
  masterKey: Buffer;
  dbPath: string;
  allowedBaseUrls: string[];
  trustedLocalUrls: string[];
  proxyHost: string;
  proxyPort: number;
  mgmtPort: number;
  // Extra host:port targets (e.g. the UI gateway) the provisioning probe must also find unreachable from the sandbox.
  mgmtProbeExtra: string[];
  openSandboxDomain: string;
  openSandboxApiKey?: string;
  openSandboxProtocol: "http" | "https";
  sandboxImage: string;
  // URL the sandbox uses to reach the model proxy on the host.
  proxyPublicUrl: string;
  achlEnabled: boolean;
  learnerPort: number;
  // Service token for the internal learner API; distinct from the operator token. Null when unset.
  learnerToken: string | null;
  thresholdProfile: "production" | "local";
  achlImage: string;
  checkerImage: string;
  /** ACHL_CHECKER_NETWORK_POLICY=off omits the sandbox networkPolicy (docker user-defined network rejects it). */
  checkerNetworkPolicy?: boolean;
  /** ACHL_CHECKER_ISOLATION=0 disables the empty network namespace for the checks (then execd reachable from uid 1000 fails closed). */
  checkerIsolation?: boolean;
  /** Models seeded into the DB at boot (AGENT_MODELS). Their endpoints are already in the two URL lists above. */
  envModels?: EnvModelConfig;
  // Directory holding dbPath; ACHL artefacts live beside the database.
  dataDir: string;
}

// The BE and the checker need Node 24 (node:sqlite, package.json engines). Pure so it can be tested; main.ts calls it at startup.
export function assertNodeMajor(version: string = process.versions.node, min = 24): void {
  if (!(Number(version.split(".")[0]) >= min)) throw new Error(`Node ${min} or newer is required (running ${version})`);
}

const DIGEST_REF = /@sha256:[0-9a-f]{64}$/;

export const DEFAULT_SANDBOX_IMAGE = "agent-sample-rust:local";
const LOOPBACK_HOSTS = new Set(["127.0.0.1", "localhost", "[::1]"]);

export interface OpenSandboxSettings {
  domain: string;
  apiKey?: string;
  protocol: "http" | "https";
  image: string;
}

// Single place for the OpenSandbox defaults; shared by loadSettings and scripts/preflight.ts.
export function resolveOpenSandbox(env: NodeJS.ProcessEnv): OpenSandboxSettings {
  const domain = env.OPEN_SANDBOX_DOMAIN || "127.0.0.1:8080";
  let hostname: string;
  try {
    hostname = new URL(`http://${domain}`).hostname;
  } catch {
    throw new Error("OPEN_SANDBOX_DOMAIN must be host[:port]");
  }
  const loopback = LOOPBACK_HOSTS.has(hostname);
  const raw = env.OPEN_SANDBOX_PROTOCOL;
  if (raw !== undefined && raw !== "" && raw !== "http" && raw !== "https") throw new Error("OPEN_SANDBOX_PROTOCOL must be http or https");
  const protocol = raw === "http" || raw === "https" ? raw : loopback ? "http" : "https";
  const apiKey = env.OPEN_SANDBOX_API_KEY || undefined;
  if (apiKey && protocol === "http" && !loopback) {
    throw new Error("OPEN_SANDBOX_API_KEY must not be sent over http to a non-loopback host; set OPEN_SANDBOX_PROTOCOL=https");
  }
  return { domain, apiKey, protocol, image: env.AGENT_SANDBOX_IMAGE || DEFAULT_SANDBOX_IMAGE };
}

// Addresses as the sandbox sees them: the proxy must be reachable there and the management port must not be.
export function sandboxClientConfig(s: Settings) {
  const url = new URL(s.proxyPublicUrl);
  if (url.hostname.startsWith("[")) throw new Error("AGENT_PROXY_PUBLIC_URL: IPv6 hosts are not supported by the sandbox probes");
  const port = url.port || (url.protocol === "https:" ? "443" : "80");
  return {
    domain: s.openSandboxDomain,
    apiKey: s.openSandboxApiKey,
    protocol: s.openSandboxProtocol,
    image: s.sandboxImage,
    managementHostPort: `${url.hostname}:${s.mgmtPort}`,
    managementProbeExtra: s.mgmtProbeExtra,
    proxyProbeHostPort: `${url.hostname}:${port}`,
  };
}

// Single source of truth for "may this exact URL be used as a provider endpoint".
export function isBaseUrlAllowed(
  value: string,
  s: Pick<Settings, "allowedBaseUrls" | "trustedLocalUrls">,
): boolean {
  return (value.startsWith("https://") && s.allowedBaseUrls.includes(value)) || s.trustedLocalUrls.includes(value);
}

function list(value: string | undefined): string[] {
  return (value ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter((item) => item.length > 0);
}

// Port the proxy listener must use so it matches AGENT_PROXY_PUBLIC_URL; null when neither variable is set.
export function proxyPortFor(env: NodeJS.ProcessEnv): number | null {
  if (env.AGENT_PROXY_PORT) return Number(env.AGENT_PROXY_PORT);
  if (!env.AGENT_PROXY_PUBLIC_URL) return null;
  const url = new URL(env.AGENT_PROXY_PUBLIC_URL);
  return Number(url.port || (url.protocol === "https:" ? 443 : 80));
}

function flag(value: string | undefined, name: string): boolean {
  if (value === undefined || value === "" || value === "0" || value === "false") return false;
  if (value === "1" || value === "true") return true;
  throw new Error(`${name} must be 0, 1, true or false`);
}

// Reads operator settings from the environment. Secrets are never logged or echoed.
export function loadSettings(env: NodeJS.ProcessEnv = process.env): Settings {
  const operatorToken = env.AGENT_OPERATOR_TOKEN ?? "";
  if (operatorToken.length < 32) throw new Error("AGENT_OPERATOR_TOKEN must be at least 32 characters");

  const masterKey = Buffer.from(env.AGENT_MASTER_KEY_B64 ?? "", "base64");
  if (masterKey.length !== 32) throw new Error("AGENT_MASTER_KEY_B64 must decode to 32 bytes");

  const port = (name: string, fallback: number): number => {
    const value = Number(env[name] ?? fallback);
    if (!Number.isInteger(value) || value < 0 || value > 65535) throw new Error(`${name} must be an integer from 0 to 65535`);
    return value;
  };

  const mgmtProbeExtra = list(env.AGENT_MGMT_PROBE_EXTRA);
  for (const t of mgmtProbeExtra) {
    try {
      splitHostPort(t);
    } catch {
      throw new Error("AGENT_MGMT_PROBE_EXTRA must be a comma-separated list of host:port");
    }
  }
  const sandbox = resolveOpenSandbox(env);
  const proxyPort = port("AGENT_PROXY_PORT", 8788);

  const learnerToken = env.AGENT_LEARNER_TOKEN || null;
  if (learnerToken !== null) {
    if (learnerToken.length < 32) throw new Error("AGENT_LEARNER_TOKEN must be at least 32 characters");
    if (learnerToken === operatorToken) throw new Error("AGENT_LEARNER_TOKEN must differ from AGENT_OPERATOR_TOKEN");
  }
  const thresholdProfile = env.ACHL_THRESHOLD_PROFILE || "local";
  if (thresholdProfile !== "production" && thresholdProfile !== "local") throw new Error("ACHL_THRESHOLD_PROFILE must be production or local");
  const achlImage = env.ACHL_SANDBOX_IMAGE || "agent-sample-achl:local";
  const checkerImage = env.ACHL_CHECKER_IMAGE || "agent-sample-checker:local";
  // Production fails closed on a mutable tag: each release records the exact images it was evaluated with (scripts/pin-image-env.sh writes them).
  if (thresholdProfile === "production") {
    for (const [name, ref] of [["AGENT_SANDBOX_IMAGE", sandbox.image], ["ACHL_SANDBOX_IMAGE", achlImage], ["ACHL_CHECKER_IMAGE", checkerImage]] as const) {
      if (!DIGEST_REF.test(ref)) throw new Error(`${name} must be pinned by digest (<repo>@sha256:<64 hex>) when ACHL_THRESHOLD_PROFILE=production`);
    }
  }
  const dbPath = env.AGENT_DB_PATH ?? "./data/agent.sqlite";
  // Env models extend the allowlists automatically: https frontier endpoints and private local endpoints, exactly as written.
  const envModels = parseEnvModels(env);
  const allowedBaseUrls = list(env.AGENT_PROVIDER_ALLOWLIST);
  const trustedLocalUrls = list(env.AGENT_TRUSTED_LOCAL_URLS);
  for (const m of envModels.models) (m.kind === "frontier" ? allowedBaseUrls : trustedLocalUrls).push(m.baseUrl);

  return {
    operatorToken,
    masterKey,
    dbPath,
    allowedBaseUrls,
    trustedLocalUrls,
    proxyHost: env.AGENT_PROXY_HOST ?? "127.0.0.1",
    proxyPort,
    mgmtPort: port("AGENT_MGMT_PORT", 8787),
    mgmtProbeExtra,
    openSandboxDomain: sandbox.domain,
    openSandboxApiKey: sandbox.apiKey,
    openSandboxProtocol: sandbox.protocol,
    sandboxImage: sandbox.image,
    proxyPublicUrl: env.AGENT_PROXY_PUBLIC_URL || `http://host.docker.internal:${proxyPort}/v1`,
    achlEnabled: flag(env.ACHL_ENABLED, "ACHL_ENABLED"),
    learnerPort: port("AGENT_LEARNER_PORT", 8789),
    learnerToken,
    thresholdProfile,
    achlImage,
    checkerImage,
    checkerNetworkPolicy: env.ACHL_CHECKER_NETWORK_POLICY !== "off",
    checkerIsolation: env.ACHL_CHECKER_ISOLATION !== "0",
    envModels,
    dataDir: dirname(dbPath),
  };
}
