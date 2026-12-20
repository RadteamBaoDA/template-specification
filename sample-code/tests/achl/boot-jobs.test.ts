import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { RETENTION_MS, startServers, type Settings } from "../../app/main.js";
import { GrantStore } from "../../app/proxy.js";
import { ALLOWED_URL } from "../fixtures.js";
import { fakeSandbox } from "./scripted-bridge.js";

import { writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import { Server as HttpServer } from "node:http";
import { describe } from "vitest";
import { ProviderStore } from "../../app/store.js";
let dir: string;
beforeEach(() => void (dir = mkdtempSync(join(tmpdir(), "achl-boot-"))));
afterEach(() => {
  vi.restoreAllMocks();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

const settings = (achlEnabled: boolean): Settings => ({
  operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
  proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
  sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled, learnerPort: 0, learnerToken: null,
  thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
});

async function boot(on: boolean): Promise<{ started: number[]; cleared: number }> {
  const set = vi.spyOn(globalThis, "setInterval");
  const clear = vi.spyOn(globalThis, "clearInterval");
  const running = startServers(settings(on), new GrantStore(), undefined, { sandbox: fakeSandbox() });
  const started = set.mock.calls.map((c) => Number(c[1]));
  const before = clear.mock.calls.length;
  await running.close();
  return { started, cleared: clear.mock.calls.length - before };
}

it("ACHL on: the projector (5 s) and retention (hourly) run, and both stop on shutdown", async () => {
  const r = await boot(true);
  expect(r.started).toEqual(expect.arrayContaining([5000, RETENTION_MS]));
  expect(r.cleared).toBeGreaterThanOrEqual(3); // rollout, projector, retention
});

it("ACHL_ENABLED=0 at boot: no projector and no retention timer (nothing writes)", async () => {
  const r = await boot(false);
  expect(r.started).not.toContain(5000);
  expect(r.started).not.toContain(RETENTION_MS);
});

it("A-M4: a persisted emergency skips the boot-time writers (seed, slot clear)", async () => {
  const first = startServers(settings(true), new GrantStore(), undefined, { sandbox: fakeSandbox() });
  await first.close();
  const { DatabaseSync } = await import("node:sqlite");
  const raw = new DatabaseSync(join(dir, "t.sqlite"));
  raw.prepare("INSERT OR REPLACE INTO achl_meta(key, value) VALUES ('emergency_off', '1')").run();
  raw.prepare("INSERT OR REPLACE INTO learning_slot(id, holder, acquired_at) VALUES (1, 'stale', 1)").run();
  raw.close();
  const second = startServers(settings(true), new GrantStore(), undefined, { sandbox: fakeSandbox() });
  await second.close();
  const check = new DatabaseSync(join(dir, "t.sqlite"));
  expect((check.prepare("SELECT holder FROM learning_slot WHERE id = 1").get() as { holder: string | null }).holder).toBe("stale");
  check.close();
});

describe("boot cleanup", () => {
  const dirs: string[] = [];
  function tempDir(): string {
    const dir = mkdtempSync(join(tmpdir(), "achl-wp4-"));
    dirs.push(dir);
    return dir;
  }
  afterEach(() => {
    vi.restoreAllMocks();
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  });

  async function freePort(): Promise<number> {
    const probe = createServer().listen(0, "127.0.0.1");
    await new Promise<void>((r) => probe.once("listening", () => r()));
    const port = (probe.address() as AddressInfo).port;
    await new Promise<void>((r) => probe.close(() => r()));
    return port;
  }

  // ---- B20: boot seeding happens before anything listens; a boot throw releases ports and the store ----------------
  describe("B20 startServers cleans up on a boot throw", () => {
    it("a throw while seeding leaves the management port free and closes the store", async () => {
      const dir = tempDir();
      const probe = createServer().listen(0, "127.0.0.1");
      await new Promise<void>((r) => probe.once("listening", () => r()));
      const mgmtPort = (probe.address() as AddressInfo).port;
      await new Promise<void>((r) => probe.close(() => r()));
      // A regular file where the data directory must be makes the baseline seed fail.
      const dataDir = join(dir, "not-a-dir");
      writeFileSync(dataDir, "x");
      const settings: Settings = {
        operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
        proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
        sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
        thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir,
      };
      expect(() => startServers(settings, new GrantStore(), undefined, { sandbox: fakeSandbox() })).toThrow();
      const again = createServer();
      await new Promise<void>((resolve, reject) => {
        again.once("error", reject);
        again.listen(mgmtPort, "127.0.0.1", () => resolve());
      });
      await new Promise<void>((r) => again.close(() => r()));
    });
  });

  describe("B20 startServers cleans up when a step after listen throws", () => {
    it("closes the bound management listener and the store, leaving the port free", async () => {
      const dir = tempDir();
      const mgmtPort = await freePort();
      const settings: Settings = {
        operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
        proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
        sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
        thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
      };
      // wireGrantUsage assigns grants.onUsage after the management listener is bound: make that assignment throw.
      const grants = new GrantStore();
      Object.defineProperty(grants, "onUsage", { set() { throw new Error("boom after listen"); } });
      const serverClose = vi.spyOn(HttpServer.prototype, "close");
      const storeClose = vi.spyOn(ProviderStore.prototype, "close");
      expect(() => startServers(settings, grants, undefined, { sandbox: fakeSandbox() })).toThrow("boom after listen");
      expect(serverClose).toHaveBeenCalled();
      expect(storeClose).toHaveBeenCalledTimes(1);
      const again = createServer();
      await new Promise<void>((resolve, reject) => {
        again.once("error", reject);
        again.listen(mgmtPort, "127.0.0.1", () => resolve());
      });
      await new Promise<void>((r) => again.close(() => r()));
    });
  });
});
