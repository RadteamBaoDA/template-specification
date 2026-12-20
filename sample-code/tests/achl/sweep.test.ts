import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, expect, it } from "vitest";
import type { Settings } from "../../app/config.js";
import { EventHub } from "../../app/events.js";
import { GrantStore } from "../../app/proxy.js";
import { ProviderStore } from "../../app/store.js";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import { OneShot } from "../../app/achl/oneshot.js";
import { drain } from "../../app/achl/projector.js";
import { qualifiedRoutes, routeProfile, seedBaselineReleases } from "../../app/achl/releases.js";
import { runSweep } from "../../app/achl/sweep.js";
import { ALLOWED_URL, SYNTHETIC_KEY } from "../fixtures.js";
import { END, FakeChecker, ScriptedBridge, checkerOut, fakeSandbox } from "./scripted-bridge.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
let dir: string;
let db: DatabaseSync;
let store: ProviderStore;
let settings: Settings;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "achl-sweep-"));
  settings = {
    operatorToken: randomBytes(32).toString("hex"), masterKey: randomBytes(32), dbPath: join(dir, "t.sqlite"), allowedBaseUrls: [ALLOWED_URL], trustedLocalUrls: [],
    proxyHost: "127.0.0.1", proxyPort: 0, mgmtPort: 0, mgmtProbeExtra: [], openSandboxDomain: "127.0.0.1:8080", openSandboxProtocol: "http",
    sandboxImage: "img", proxyPublicUrl: "http://host.docker.internal:8788/v1", achlEnabled: true, learnerPort: 0, learnerToken: null,
    thresholdProfile: "local", achlImage: "agent-sample-achl:local", checkerImage: "chk", dataDir: dir,
  };
  store = new ProviderStore(settings.dbPath, settings.masterKey, settings);
  db = openAchlDb(settings.dbPath);
  seedAchl(db, SEED_ROOT);
});
afterEach(() => {
  db.close();
  store.close();
  rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
});

it("a sweep run is recorded with origin sweep (P-2), a study rollout stays eval, and the trigger query counts only the former", async () => {
  const provider = store.create({ name: "p", baseUrl: ALLOWED_URL, model: "m1", apiKey: SYNTHETIC_KEY });
  expect(qualifiedRoutes(db)).toEqual([]); // no qualified route yet: nothing seeded, nothing to sweep
  await expect(runSweep({ db, settings, oneshot: {} as OneShot })).rejects.toThrow("no_qualified_route");
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 1, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
  seedBaselineReleases(db, dir, { image: settings.achlImage, thresholdProfile: "local" });
  expect(qualifiedRoutes(db).map((r) => r.providerId)).toEqual([provider.id]);

  const bridges = [new ScriptedBridge([{ lines: [END], files: { "report.md": "x\n" } }]), new ScriptedBridge([{ lines: [END], files: { "report.md": "x\n" } }])];
  const checker = new FakeChecker([checkerOut({ "office.safety": "pass", "office.coverage": "fail" }), checkerOut({ "office.safety": "pass", "office.coverage": "pass" })]);
  const oneshot = new OneShot({ db, store, hub: new EventHub(store, 60_000), grants: new GrantStore(), sandbox: fakeSandbox(), checker, settings, retryMs: 5, bridgeFactory: () => bridges.shift()! });
  const done = await runSweep({ db, settings, oneshot }, { family: "workbuddy_office", limitPerFamily: 1 });
  expect(done).toEqual({ runs: 1, failed: 0 });
  // an eval-origin rollout, as a study makes
  const fixture = (db.prepare("SELECT id FROM achl_fixture WHERE scope = 'local' AND body LIKE '%workbuddy_office%' AND body LIKE '%\"dev\"%' LIMIT 1").get() as { id: string }).id;
  const stable = (db.prepare("SELECT stable_digest AS d FROM achl_deployment WHERE stable_digest IS NOT NULL AND cell IN (SELECT cell FROM achl_release WHERE manifest LIKE '%workbuddy_office%') LIMIT 1").get() as { d: string }).d;
  await oneshot.runFixture({ fixtureId: fixture, packageDigest: stable, profile: { profileId: routeProfile(provider.id, "m1", 1), provider: provider.id }, origin: "eval" });
  // I-1: a route revised after the cell was pinned (or a profile the package was not built for) never runs on the cell
  await expect(oneshot.runFixture({ fixtureId: fixture, packageDigest: stable, profile: { profileId: routeProfile(provider.id, "m1", 2), provider: provider.id }, origin: "eval" })).rejects.toThrow("solver_unpinned");
  db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, 2, '[]', 0, 'local', 1, 'live-qualified')").run(provider.id);
  await expect(oneshot.runFixture({ fixtureId: fixture, packageDigest: stable, profile: { profileId: routeProfile(provider.id, "m1", 1), provider: provider.id }, origin: "eval" })).rejects.toThrow("solver_unpinned");
  db.prepare("DELETE FROM achl_route WHERE route_revision = 2").run();
  drain(db);
  const origins = db.prepare("SELECT origin, SUM(runs) AS runs FROM achl_bucket GROUP BY origin").all() as { origin: string; runs: number }[];
  expect(origins).toEqual([{ origin: "eval", runs: 1 }, { origin: "sweep", runs: 1 }]);
  const counted = db.prepare("SELECT SUM(runs) AS n FROM achl_bucket WHERE origin <> 'eval'").get() as { n: number }; // the predicate triggers.ts uses
  expect(counted.n).toBe(1);
});
