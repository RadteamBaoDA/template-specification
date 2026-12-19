export interface Settings {
  operatorToken: string;
  masterKey: Buffer;
  dbPath: string;
  allowedBaseUrls: string[];
  trustedLocalUrls: string[];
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

  return {
    operatorToken,
    masterKey,
    dbPath: env.AGENT_DB_PATH ?? "./data/agent.sqlite",
    allowedBaseUrls: list(env.AGENT_PROVIDER_ALLOWLIST),
    trustedLocalUrls: list(env.AGENT_TRUSTED_LOCAL_URLS),
  };
}
