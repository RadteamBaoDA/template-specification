export interface Settings {
  operatorToken: string;
  masterKey: Buffer;
  dbPath: string;
  allowedBaseUrls: string[];
  trustedLocalUrls: string[];
  proxyHost: string;
  proxyPort: number;
  mgmtPort: number;
  // Optional so existing fixtures stay valid; main.ts applies the defaults.
  openSandboxDomain?: string;
  openSandboxApiKey?: string;
  sandboxImage?: string;
  proxyPublicUrl?: string;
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

  return {
    operatorToken,
    masterKey,
    dbPath: env.AGENT_DB_PATH ?? "./data/agent.sqlite",
    allowedBaseUrls: list(env.AGENT_PROVIDER_ALLOWLIST),
    trustedLocalUrls: list(env.AGENT_TRUSTED_LOCAL_URLS),
    proxyHost: env.AGENT_PROXY_HOST ?? "127.0.0.1",
    proxyPort: port("AGENT_PROXY_PORT", 8788),
    mgmtPort: port("AGENT_MGMT_PORT", 8787),
    openSandboxDomain: env.OPEN_SANDBOX_DOMAIN || undefined,
    openSandboxApiKey: env.OPEN_SANDBOX_API_KEY || undefined,
    sandboxImage: env.AGENT_SANDBOX_IMAGE || undefined,
    proxyPublicUrl: env.AGENT_PROXY_PUBLIC_URL || undefined,
  };
}
