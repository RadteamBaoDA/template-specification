import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { RETENTION_MS, startServers, type Settings } from "../../app/main.js";
import { GrantStore } from "../../app/proxy.js";
import { ALLOWED_URL } from "../fixtures.js";
import { fakeSandbox } from "./scripted-bridge.js";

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
