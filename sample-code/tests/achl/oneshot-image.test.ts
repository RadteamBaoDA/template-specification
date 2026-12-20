import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it, vi } from "vitest";
import { GrantStore } from "../../app/proxy.js";
import { ALLOWED_URL } from "../fixtures.js";

const images: string[] = [];
vi.mock("../../app/sandbox.js", async (orig) => {
  const m = await orig<typeof import("../../app/sandbox.js")>();
  return { ...m, createSandboxClient: (cfg: Parameters<typeof m.createSandboxClient>[0]) => (images.push(cfg.image), m.createSandboxClient(cfg)) };
});

it("M-1: the verified-run sandbox client is built with ACHL_SANDBOX_IMAGE, not the plain agent image", async () => {
  const { startServers } = await import("../../app/main.js");
  const dir = mkdtempSync(join(tmpdir(), "achl-img-"));
  try {
    const running = startServers(
      { operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [], proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http", sandboxImage: "plain-agent-img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null, thresholdProfile: "local", achlImage: "achl-img", checkerImage: "chk", dataDir: dir },
      new GrantStore(),
    );
    await running.close();
    expect(images).toContain("achl-img");
    expect(images[images.length - 1]).toBe("achl-img");
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  }
});
