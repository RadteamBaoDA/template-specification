import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import { Server as HttpServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../../app/config.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { storeUpload } from "../../app/achl/files.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { cancelHolder } from "../../app/achl/learning-slot.js";
import { routeProfile, seedBaselineReleases } from "../../app/achl/releases.js";
import { startServers } from "../../app/main.js";
import { main as sweepMain } from "../../scripts/achl-sweep.js";
import { readFileSync } from "node:fs";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, FakeChecker, ScriptedBridge, checkerOut, fakeSandbox, type FakeSandbox } from "./scripted-bridge.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const PASS = { "prof.artifacts": "pass", "prof.totals": "pass" } as const;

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

// ---- B19: a failing schema setup must not leak the open handle ------------------------------------------------------
describe("B19 openAchlDb closes the handle when setup throws", () => {
  it("closes the connection once and rethrows", () => {
    const path = join(tempDir(), "view.sqlite");
    const raw = new DatabaseSync(path);
    raw.exec("CREATE VIEW achl_route AS SELECT 1 AS x"); // the CREATE TABLE of the same name fails
    raw.close();
    const close = vi.spyOn(DatabaseSync.prototype, "close");
    expect(() => openAchlDb(path)).toThrow();
    expect(close).toHaveBeenCalledTimes(1);
  });
});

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

// ---- B21 / B22: one-shot run deliverables and shutdown --------------------------------------------------------------
interface H {
  dir: string;
  settings: Settings;
  store: ProviderStore;
  db: DatabaseSync;
  hub: EventHub;
  grants: GrantStore;
  sandbox: FakeSandbox;
  providerId: string;
  oneshot: (bridge: ScriptedBridge, checker: FakeChecker) => OneShot;
}
let h: H;
function setup(): H {
  const dir = tempDir();
  const settings: Settings = {
    operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  const store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  const db = openAchlDb(settings.dbPath);
  seedAchl(db, SEED_ROOT);
  const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
  seedBaselineReleases(db, dir, { image: settings.achlImage });
  const hub = new EventHub(store, 60_000);
  const grants = new GrantStore();
  const sandbox = fakeSandbox();
  storeUpload(db, dir, { name: "ledger.csv", bytes: Buffer.from("quarter,amount\nq1,1\n"), templateId: "jobbench_professional" });
  return {
    dir, settings, store, db, hub, grants, sandbox, providerId: provider.id,
    oneshot: (bridge, checker) => new OneShot({ db, store, hub, grants, sandbox, checker, settings, bridgeFactory: () => bridge }),
  };
}
beforeEach(() => {
  h = setup();
});
afterEach(() => {
  h.db.close();
  h.store.close();
});

describe("B21 one-shot deliverables", () => {
  it("a binary file ahead of a text file in sort order does not hide the text file or the cap", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    const big = Buffer.alloc(2 * 1024 * 1024, 0xff); // binary, over the 1 MiB deliverable cap
    const bridge = new ScriptedBridge([{ lines: [END], files: { "a.bin": big, "b.txt": "hello\n" } }]);
    const r = await h.oneshot(bridge, new FakeChecker([checkerOut(PASS)])).runFixture({
      fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1",
    });
    expect(Object.keys(r.deliverables)).toEqual(["b.txt"]);
    expect(r.omittedDeliverables).toBe(1);
  });
});

describe("B21 over-cap deliverable", () => {
  it("a text file over the cap is counted as omitted and later files are still delivered", async () => {
    const fx = h.db.prepare("SELECT id FROM achl_fixture WHERE family = 'jobbench_professional' LIMIT 1").get() as { id: string };
    const digest = (h.db.prepare("SELECT digest FROM achl_release LIMIT 1").get() as { digest: string }).digest;
    const huge = Buffer.from("x".repeat(1024 * 1024 + 1), "utf8"); // valid UTF-8, one byte over the 1 MiB cap
    const bridge = new ScriptedBridge([{ lines: [END], files: { "a.txt": huge, "b.txt": "hello\n" } }]);
    const r = await h.oneshot(bridge, new FakeChecker([checkerOut(PASS)])).runFixture({
      fixtureId: fx.id, packageDigest: digest, profile: { profileId: routeProfile(h.providerId, "m1", 1), provider: h.providerId }, origin: "eval", studyId: "st1",
    });
    expect(Object.keys(r.deliverables)).toEqual(["b.txt"]);
    expect(r.omittedDeliverables).toBe(1);
  });
});

describe("B22 shutdown releases the emergency-switch hook", () => {
  it("a stopped instance is not stopped again by cancelHolder", async () => {
    const o = h.oneshot(new ScriptedBridge([]), new FakeChecker([]));
    const stop = vi.spyOn(OneShot.prototype, "stop");
    (o as unknown as { slotRun: string | null }).slotRun = "run-x";
    await o.shutdown(50);
    cancelHolder();
    expect(stop).not.toHaveBeenCalled();
  });
});

// ---- B24: the public provider says whether the boot seed owns it ---------------------------------------------------
describe("B24 provider listing marks env-managed rows", () => {
  it("envManaged is true for an env-seeded provider and false for a UI-created one", () => {
    const dir = tempDir();
    const store = new ProviderStore(join(dir, "p.sqlite"), randomBytes(32), { allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [] });
    store.upsertEnvProvider({ name: "env-model", baseUrl: ALLOWED_URL, model: "m", apiKey: null });
    store.create({ name: "ui-model", baseUrl: ALLOWED_URL, model: "m", apiKey: null });
    const byName = Object.fromEntries(store.listPublic().map((p) => [p.name, p]));
    expect(byName["env-model"]).toMatchObject({ envManaged: true });
    expect(byName["ui-model"]).toMatchObject({ envManaged: false });
    store.close();
  });
});

// ---- B26: the sweep refuses when the app listens on a non-loopback proxy host ---------------------------------------
describe("B26 achl-sweep port check follows the proxy host", () => {
  it("refuses with app_running when the proxy listens only on a non-loopback address", async () => {
    const srv = createServer();
    try {
      await new Promise<void>((resolve, reject) => {
        srv.once("error", reject);
        srv.listen(0, "127.0.0.2", () => resolve());
      });
    } catch {
      return; // this host cannot bind a second loopback address; the check cannot be exercised here
    }
    const port = (srv.address() as AddressInfo).port;
    const dir = tempDir();
    const dbPath = join(dir, "t.sqlite");
    const err = vi.spyOn(console, "error").mockImplementation(() => undefined);
    try {
      const env = {
        AGENT_OPERATOR_TOKEN: "o".repeat(40), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64"), ACHL_ENABLED: "1",
        AGENT_DB_PATH: dbPath, AGENT_MGMT_PORT: "0", AGENT_PROXY_PORT: String(port), AGENT_PROXY_HOST: "127.0.0.2",
      } as NodeJS.ProcessEnv;
      expect(await sweepMain([], env)).toBe(1);
      expect(err.mock.calls.flat().join(" ")).toContain("app_running");
    } finally {
      err.mockRestore();
      await new Promise<void>((r) => srv.close(() => r()));
    }
  });
});

// ---- B27: the live-loop step 9 name says what it checks ------------------------------------------------------------
describe("B27 live-loop step 9 name", () => {
  it("names the registered-provider and metered-spend check", () => {
    const src = readFileSync(join(fileURLToPath(new URL("../../scripts/", import.meta.url)), "achl-live-loop.ts"), "utf8");
    expect(src).toContain('name: "every loop run names a registered provider; study spend is metered"');
  });
});
