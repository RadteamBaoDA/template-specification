import { DatabaseSync } from "node:sqlite";
import { describe, expect, it } from "vitest";
import { MICRO, setRoutePrice, usdFor } from "../../app/achl/budget.js";
import { openAchlDb } from "../../app/achl/db.js";

import { wireGrantUsage } from "../../app/achl/budget.js";
import { GrantStore } from "../../app/proxy.js";
describe("usdFor", () => {
  const db: DatabaseSync = openAchlDb(":memory:");
  setRoutePrice(db, "local", "p", 1, 3, 15);
  it("prices usage as (in*pi + out*po) / 1e6", () => {
    expect(MICRO).toBe(1_000_000);
    expect(usdFor(db, "local", "p", 1, { known: true, input: 1000, output: 200 })).toBe((1000 * 3 + 200 * 15) / 1_000_000);
  });
  it("is null for unknown usage or an unpriced route/scope", () => {
    expect(usdFor(db, "local", "p", 1, { known: false, input: 1, output: 1 })).toBeNull();
    expect(usdFor(db, "local", "p", 2, { known: true, input: 1, output: 1 })).toBeNull();
    expect(usdFor(db, "other", "p", 1, { known: true, input: 1, output: 1 })).toBeNull();
  });
});

describe("B4 budget hook falls back to unknown charge", () => {
  it("records an unknown charge when the price lookup throws", () => {
    const db = openAchlDb(":memory:");
    db.prepare("INSERT INTO achl_study(scope, id, cell, code, window_end, fixture_revision, status) VALUES ('local','s1','c','x','w',1,'leased')").run();
    db.exec("DROP TABLE achl_route_price");
    const grants = new GrantStore();
    wireGrantUsage(db, grants);
    const g = { runId: "r", providerId: "p", purpose: "run", studyId: "s1", achl: { routeRevision: "1" } } as never;
    grants.record(g, { input: 1, output: 1, known: true });
    expect((db.prepare("SELECT COUNT(*) AS n FROM achl_charge_unknown").get() as { n: number }).n).toBe(1);
    db.close();
  });
});
