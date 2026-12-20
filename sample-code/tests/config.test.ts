import { describe, expect, it } from "vitest";
import { loadSettings, proxyPortFor, resolveOpenSandbox, sandboxClientConfig } from "../app/config.js";

const base = {
  AGENT_OPERATOR_TOKEN: "x".repeat(32),
  AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"),
};

describe("checker flags (M-2)", () => {
  it("isolation defaults on, off only for ACHL_CHECKER_ISOLATION=0; network policy deny unless exactly off", () => {
    expect(loadSettings(base)).toMatchObject({ checkerIsolation: true, checkerNetworkPolicy: true });
    expect(loadSettings({ ...base, ACHL_CHECKER_ISOLATION: "1" }).checkerIsolation).toBe(true);
    expect(loadSettings({ ...base, ACHL_CHECKER_ISOLATION: "0" }).checkerIsolation).toBe(false);
    expect(loadSettings({ ...base, ACHL_CHECKER_NETWORK_POLICY: "off" }).checkerNetworkPolicy).toBe(false);
    expect(loadSettings({ ...base, ACHL_CHECKER_NETWORK_POLICY: "deny" }).checkerNetworkPolicy).toBe(true);
  });
});

describe("loadSettings OpenSandbox defaults (M1)", () => {
  it("defaults domain, protocol, image and proxy public URL in one place", () => {
    const s = loadSettings(base);
    expect(s).toMatchObject({
      openSandboxDomain: "127.0.0.1:8080",
      openSandboxProtocol: "http",
      sandboxImage: "agent-sample-rust:local",
      proxyPublicUrl: "http://host.docker.internal:8788/v1",
    });
    expect(s.openSandboxApiKey).toBeUndefined();
  });

  it("defaults to https for a non-loopback domain and honours OPEN_SANDBOX_PROTOCOL", () => {
    expect(loadSettings({ ...base, OPEN_SANDBOX_DOMAIN: "sandbox.example.com" }).openSandboxProtocol).toBe("https");
    expect(loadSettings({ ...base, OPEN_SANDBOX_DOMAIN: "localhost:8080" }).openSandboxProtocol).toBe("http");
    expect(loadSettings({ ...base, OPEN_SANDBOX_DOMAIN: "[::1]:8080" }).openSandboxProtocol).toBe("http");
    expect(loadSettings({ ...base, OPEN_SANDBOX_DOMAIN: "sandbox.example.com", OPEN_SANDBOX_PROTOCOL: "http" }).openSandboxProtocol).toBe("http");
    expect(() => loadSettings({ ...base, OPEN_SANDBOX_PROTOCOL: "ftp" })).toThrow(/OPEN_SANDBOX_PROTOCOL/);
  });

  it("refuses an API key over http to a non-loopback host, without echoing the key", () => {
    const env = { ...base, OPEN_SANDBOX_DOMAIN: "sandbox.example.com:8080", OPEN_SANDBOX_PROTOCOL: "http", OPEN_SANDBOX_API_KEY: "key-secret-value" };
    expect(() => loadSettings(env)).toThrow(/OPEN_SANDBOX_API_KEY.*https/s);
    try {
      loadSettings(env);
    } catch (e) {
      expect((e as Error).message).not.toContain("key-secret-value");
    }
    expect(loadSettings({ ...env, OPEN_SANDBOX_DOMAIN: "127.0.0.1:8080" }).openSandboxApiKey).toBe("key-secret-value");
    expect(loadSettings({ ...env, OPEN_SANDBOX_PROTOCOL: "https" }).openSandboxProtocol).toBe("https");
  });

  it("is shared with preflight through resolveOpenSandbox", () => {
    expect(resolveOpenSandbox({})).toMatchObject({ domain: "127.0.0.1:8080", protocol: "http", image: "agent-sample-rust:local" });
  });
});

describe("sandboxClientConfig probe targets (I2)", () => {
  const settings = (proxyPublicUrl: string, mgmtPort = 8787) => ({ ...loadSettings(base), proxyPublicUrl, mgmtPort });

  it("probes management on the host address the sandbox uses to reach the proxy, not 127.0.0.1", () => {
    const c = sandboxClientConfig(settings("http://10.1.2.3:8788/v1"));
    expect(c.managementHostPort).toBe("10.1.2.3:8787");
    expect(c.proxyProbeHostPort).toBe("10.1.2.3:8788");
  });

  it("uses the scheme default port when the URL has none", () => {
    expect(sandboxClientConfig(settings("http://proxy.test/v1")).proxyProbeHostPort).toBe("proxy.test:80");
    expect(sandboxClientConfig(settings("https://proxy.test/v1")).proxyProbeHostPort).toBe("proxy.test:443");
  });

  it("parses AGENT_MGMT_PROBE_EXTRA into extra probe targets and rejects invalid entries at load", () => {
    expect(loadSettings(base).mgmtProbeExtra).toEqual([]);
    const s = loadSettings({ ...base, AGENT_MGMT_PROBE_EXTRA: "host.docker.internal:8790, 172.28.250.10:8787" });
    expect(s.mgmtProbeExtra).toEqual(["host.docker.internal:8790", "172.28.250.10:8787"]);
    expect(sandboxClientConfig({ ...s, proxyPublicUrl: "http://10.1.2.3:8788/v1" }).managementProbeExtra).toEqual(s.mgmtProbeExtra);
    expect(() => loadSettings({ ...base, AGENT_MGMT_PROBE_EXTRA: "nohostport" })).toThrow(/AGENT_MGMT_PROBE_EXTRA/);
    expect(() => loadSettings({ ...base, AGENT_MGMT_PROBE_EXTRA: "h:99999" })).toThrow(/AGENT_MGMT_PROBE_EXTRA/);
  });

  it("rejects an IPv6 proxy URL with a clear error", () => {
    expect(() => sandboxClientConfig(settings("http://[::1]:8788/v1"))).toThrow(/IPv6/);
  });
});

describe("proxyPortFor (M3): the proxy listener must match the URL the sandbox is told to use", () => {
  it("prefers AGENT_PROXY_PORT, then the public URL's port, then null (caller picks a free port)", () => {
    expect(proxyPortFor({ AGENT_PROXY_PORT: "9100", AGENT_PROXY_PUBLIC_URL: "http://h:9200/v1" })).toBe(9100);
    expect(proxyPortFor({ AGENT_PROXY_PUBLIC_URL: "http://host.docker.internal:9200/v1" })).toBe(9200);
    expect(proxyPortFor({ AGENT_PROXY_PUBLIC_URL: "https://proxy.example/v1" })).toBe(443);
    expect(proxyPortFor({ AGENT_PROXY_PUBLIC_URL: "http://proxy.example/v1" })).toBe(80);
    expect(proxyPortFor({})).toBeNull();
  });
});

describe("ACHL settings", () => {
  it("defaults: disabled, port 8789, no learner token, local profile, default images, dataDir from dbPath", () => {
    const s = loadSettings({ ...base, AGENT_DB_PATH: "/var/lib/agent/agent.sqlite" });
    expect(s).toMatchObject({
      achlEnabled: false,
      learnerPort: 8789,
      learnerToken: null,
      thresholdProfile: "local",
      achlImage: "agent-sample-achl:local",
      checkerImage: "agent-sample-checker:local",
      dataDir: "/var/lib/agent",
    });
  });

  it("reads ACHL_ENABLED, AGENT_LEARNER_PORT, ACHL_THRESHOLD_PROFILE and the image overrides", () => {
    const s = loadSettings({
      ...base,
      ACHL_ENABLED: "1",
      AGENT_LEARNER_PORT: "9001",
      ACHL_THRESHOLD_PROFILE: "production",
      AGENT_SANDBOX_IMAGE: `r@sha256:${"c".repeat(64)}`,
      ACHL_SANDBOX_IMAGE: `img@sha256:${"a".repeat(64)}`,
      ACHL_CHECKER_IMAGE: `img@sha256:${"b".repeat(64)}`,
    });
    expect(s).toMatchObject({ achlEnabled: true, learnerPort: 9001, thresholdProfile: "production", achlImage: `img@sha256:${"a".repeat(64)}`, checkerImage: `img@sha256:${"b".repeat(64)}` });
    expect(() => loadSettings({ ...base, ACHL_THRESHOLD_PROFILE: "staging" })).toThrow(/ACHL_THRESHOLD_PROFILE/);
    expect(() => loadSettings({ ...base, ACHL_ENABLED: "yes" })).toThrow(/ACHL_ENABLED/);
  });

  it("rejects a learner token shorter than 32 characters or equal to the operator token, without echoing it", () => {
    expect(loadSettings({ ...base, AGENT_LEARNER_TOKEN: "y".repeat(32) }).learnerToken).toBe("y".repeat(32));
    expect(() => loadSettings({ ...base, AGENT_LEARNER_TOKEN: "short-token" })).toThrow(/AGENT_LEARNER_TOKEN/);
    expect(() => loadSettings({ ...base, AGENT_LEARNER_TOKEN: base.AGENT_OPERATOR_TOKEN })).toThrow(/AGENT_LEARNER_TOKEN/);
    try {
      loadSettings({ ...base, AGENT_LEARNER_TOKEN: "short-token" });
    } catch (e) {
      expect((e as Error).message).not.toContain("short-token");
    }
  });
});
