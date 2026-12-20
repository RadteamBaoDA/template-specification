import { DatabaseSync } from "node:sqlite";
import { describe, expect, it } from "vitest";
import { MICRO, setRoutePrice, usdFor } from "../../app/achl/budget.js";
import { openAchlDb } from "../../app/achl/db.js";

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
