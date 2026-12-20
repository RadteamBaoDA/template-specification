import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { seedAchl } from "../../app/achl/fixtures.js";
import type { PackageManifest } from "../../app/achl/packages.js";
import {
  RELEASE_SCOPE,
  SEED_LIMITS,
  SEED_TOOLS,
  casDeployment,
  cellKey,
  classifyRisk,
  createRelease,
  diffReleases,
  finalDecision,
  getRelease,
  registerCell,
  revokeItem,
  reactivateRelease,
  ACHL_POLICY,
  seedBaselineReleases,
  qualifiedRoutes,
  cellSolver,
  getCellIdentity,
  seedCellIdentity,
  setReleaseStatus,
  storeFragment,
  type DiffEntry,
  type EvidenceDecision,
  type ReleaseDraft,
  type RiskClass,
} from "../../app/achl/releases.js";
import { FAMILIES, SEED_CATALOG, type Template } from "../../app/achl/templates.js";
import { loadSettings } from "../../app/config.js";
import { resolveRelease } from "../../app/achl/resolve.js";
import type { DatabaseSync } from "node:sqlite";
import { OFFICE, OFFICE_CELL, addItem, create, digestOf, itemsOf, mkDraft, registerOffice, sha } from "./release-helpers.js";

const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const ACCEPTED_TOOLS = ["read", "write", "edit", "grep", "find", "ls", "update_plan"];

const dirs: string[] = [];
const dbs: DatabaseSync[] = [];
afterEach(() => {
  for (const d of dbs.splice(0)) d.close();
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function tmp(): string {
  const dir = mkdtempSync(join(tmpdir(), "achl-rel-"));
  dirs.push(dir);
  return dir;
}
let DATA = "";
function openDb(): DatabaseSync {
  const db = openAchlDb(join(tmp(), "achl.db"));
  dbs.push(db);
  DATA = tmp();
  return db;
}
function catalogDb(): DatabaseSync {
  const db = openDb();
  addItem(db, "base@1", "prompt");
  addItem(db, "s1@1", "skill");
  addItem(db, "s2@1", "skill");
  registerOffice(db);
  return db;
}

function manifest(over: Partial<PackageManifest> = {}): PackageManifest {
  return {
    schema: 1,
    release: "r",
    family: "workbuddy_office",
    profile: "production",
    image: "img",
    policy: "p",
    prompt: "base@1",
    skill: "s1@1",
    active: ["read", "write", "edit"],
    deferred: [],
    checks: ["office.coverage"],
    limits: { turns: 10, repairs: 1, delegates: 0, toolCalls: 50 },
    ...over,
  };
}
const SAME: Array<[string, string]> = [["base@1", "prompt"], ["s1@1", "skill"]];
// Root release draft with a real manifest digest (the digest is the manifest hash).
function draft(name: string, m: Partial<PackageManifest> = {}, ids: Array<[string, string]> = SAME, cell = OFFICE_CELL, parent: string | null = null): ReleaseDraft {
  return mkDraft(manifest({ release: name, ...m }), ids, cell, parent);
}
let curParent = "";
// Child draft for diffReleases: parent defaults to the stable parent set up by withParent.
function child(ids: Array<[string, string]>, m: Partial<PackageManifest> = {}, cell = OFFICE_CELL, parent = curParent): ReleaseDraft {
  return { ...mkDraft(manifest({ release: "child", ...m }), ids, cell, parent), digest: "child" };
}
const kinds = (d: DiffEntry[]): string[] => d.map((e) => e.kind);

// Parent release in OFFICE_CELL, promoted to the cell's stable release.
function withParent(m: Partial<PackageManifest> = {}): DatabaseSync {
  const db = catalogDb();
  const d = draft("parent", m);
  create(db, DATA, d);
  setReleaseStatus(db, d.digest, "stable", "test", []);
  casDeployment(db, OFFICE_CELL, 0, { stableDigest: d.digest });
  curParent = d.digest;
  return db;
}
const P = (db: DatabaseSync) => getRelease(db, curParent)!;

describe("classifyRisk", () => {
  const rows: Array<[string, DiffEntry[], RiskClass]> = [
    ["visibility_reduction", [{ kind: "visibility_reduction" }], "R0"],
    ["context_bounds", [{ kind: "context_bounds" }], "R0"],
    ["approved_fragment", [{ kind: "approved_fragment" }], "R1"],
    ["workflow_choice", [{ kind: "workflow_choice" }], "R1"],
    ["novel_text", [{ kind: "novel_text" }], "R2"],
    ["new_prompt", [{ kind: "new_prompt" }], "R2"],
    ["model_route", [{ kind: "model_route" }], "R2"],
    ["code", [{ kind: "code" }], "R3"],
    ["plugin", [{ kind: "plugin" }], "R3"],
    ["transitiveExecutable flag", [{ kind: "approved_fragment", transitiveExecutable: true }], "R3"],
    ["authorityExpansion flag", [{ kind: "context_bounds", authorityExpansion: true }], "R3"],
    ["empty diff", [], "UNKNOWN"],
    ["unknown kind", [{ kind: "mystery" }], "UNKNOWN"],
    ["R1 + R3 -> R3", [{ kind: "approved_fragment" }, { kind: "code" }], "R3"],
    ["UNKNOWN + R1 -> UNKNOWN", [{ kind: "mystery" }, { kind: "approved_fragment" }], "UNKNOWN"],
    ["UNKNOWN + R3 -> R3", [{ kind: "mystery" }, { kind: "plugin" }], "R3"],
    ["R0 + R2 -> R2", [{ kind: "context_bounds" }, { kind: "novel_text" }], "R2"],
  ];
  it.each(rows)("%s", (_name, diff, expected) => {
    expect(classifyRisk(diff)).toBe(expected);
  });
});

describe("diffReleases", () => {
  const risk = (db: DatabaseSync, c: ReleaseDraft): RiskClass => classifyRisk(diffReleases(db, P(db), c));

  it("maps a narrowed tool list plus an approved skill switch to R1 and a tool addition to UNKNOWN", () => {
    const db = withParent();
    const d = diffReleases(db, P(db), child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1", active: ["read"] }));
    expect(classifyRisk(d)).toBe("R1");
    expect(kinds(d)).toEqual(expect.arrayContaining(["visibility_reduction", "workflow_choice", "approved_fragment"]));
    expect(risk(db, child(SAME, { active: ["read", "write", "edit", "bash"] }))).toBe("UNKNOWN");
  });

  it("reviewer probe 1: bash added to deferred, checks emptied, skill switched is never R0/R1", () => {
    const db = withParent();
    const d = diffReleases(db, P(db), child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1", deferred: ["bash"], checks: [] }));
    expect(kinds(d)).toEqual(expect.arrayContaining(["tool_expansion", "checks_removed"]));
    expect(["UNKNOWN", "R3"]).toContain(classifyRisk(d));
  });

  it("reviewer probe 2: skill switched to an id outside the item set is UNKNOWN, and items/itemIds mismatch is rejected", () => {
    const db = withParent();
    const d = diffReleases(db, P(db), child([["base@1", "prompt"]], { skill: "evil@1", active: ["read"] }));
    expect(kinds(d)).toContain("unresolved_item_ref");
    expect(classifyRisk(d)).toBe("UNKNOWN");
    const mismatched = { ...child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1" }), items: [] };
    expect(() => diffReleases(db, P(db), mismatched)).toThrow(/items and itemIds differ/);
    expect(() => createRelease(db, mismatched, DATA)).toThrow(/items and itemIds differ/);
  });

  it.each([
    ["new deferred tool", { deferred: ["grep", "bash"] }],
    ["tool moved deferred -> active", { active: ["read", "write", "edit", "grep"], deferred: [] }],
  ])("%s is tool_expansion", (_n, m) => {
    const db = withParent({ deferred: ["grep"] });
    const d = diffReleases(db, P(db), child(SAME, m));
    expect(kinds(d)).toContain("tool_expansion");
    expect(classifyRisk(d)).toBe("UNKNOWN");
  });

  it("tool removed from active/deferred is a visibility reduction (R0)", () => {
    const db = withParent();
    expect(risk(db, child(SAME, { active: ["read"] }))).toBe("R0");
  });

  it.each<[string, PackageManifest["limits"], string, RiskClass]>([
    ["turns up", { turns: 11, repairs: 1, delegates: 0, toolCalls: 50 }, "limits_expansion", "UNKNOWN"],
    ["repairs up", { turns: 10, repairs: 2, delegates: 0, toolCalls: 50 }, "limits_expansion", "UNKNOWN"],
    ["toolCalls up", { turns: 10, repairs: 1, delegates: 0, toolCalls: 51 }, "limits_expansion", "UNKNOWN"],
    ["toolCalls removed (unbounded)", { turns: 10, repairs: 1, delegates: 0 }, "limits_expansion", "UNKNOWN"],
    ["delegates up", { turns: 10, repairs: 1, delegates: 1 as unknown as 0, toolCalls: 50 }, "limits_expansion", "UNKNOWN"],
    ["turns down", { turns: 9, repairs: 1, delegates: 0, toolCalls: 50 }, "context_bounds", "R0"],
    ["toolCalls down", { turns: 10, repairs: 1, delegates: 0, toolCalls: 40 }, "context_bounds", "R0"],
    ["turns down, repairs up", { turns: 9, repairs: 2, delegates: 0, toolCalls: 50 }, "limits_expansion", "UNKNOWN"],
  ])("limits %s", (_n, limits, kind, expected) => {
    const db = withParent();
    const d = diffReleases(db, P(db), child(SAME, { limits }));
    expect(kinds(d)).toContain(kind);
    expect(classifyRisk(d)).toBe(expected);
  });

  it("removed checks hold and are never R0/R1; a changed check set holds as well", () => {
    const db = withParent();
    expect(risk(db, child(SAME, { checks: [] }))).toBe("UNKNOWN");
    expect(risk(db, child(SAME, { checks: ["office.coverage", "office.safety"] }))).toBe("UNKNOWN");
  });

  it.each([["family", { family: "lab_legal" }], ["profile", { profile: "local" }], ["image", { image: "other" }], ["policy", { policy: "q" }]])(
    "changed %s is R3",
    (_n, m) => {
      const db = withParent();
      expect(risk(db, child(SAME, m))).toBe("R3");
    },
  );

  it("an unclassified or unknown manifest field difference is UNKNOWN", () => {
    const db = withParent();
    expect(risk(db, child(SAME, { extraField: "x" } as unknown as Partial<PackageManifest>))).toBe("UNKNOWN");
    expect(risk(db, child(SAME, { schema: 2 } as unknown as Partial<PackageManifest>))).toBe("UNKNOWN");
  });

  it("an identical child yields an empty diff (UNKNOWN: nothing to qualify)", () => {
    const db = withParent();
    expect(diffReleases(db, P(db), child(SAME))).toEqual([]);
  });

  it("approval comes from the DB, not the caller: unapproved or unknown items are novel text (R2)", () => {
    const db = withParent();
    addItem(db, "pending-skill@1", "skill", "pending");
    const pending = diffReleases(db, P(db), child([["base@1", "prompt"], ["pending-skill@1", "skill"]], { skill: "pending-skill@1" }));
    expect(kinds(pending)).toContain("novel_text");
    expect(classifyRisk(pending)).toBe("R2");
    const unknown = diffReleases(db, P(db), child([["base@1", "prompt"], ["ghost@1", "skill"]], { skill: "ghost@1" }));
    expect(classifyRisk(unknown)).toBe("R2");
    const newPrompt = diffReleases(db, P(db), child([["fresh@1", "prompt"], ["s1@1", "skill"]], { prompt: "fresh@1" }));
    expect(kinds(newPrompt)).toContain("new_prompt");
    expect(classifyRisk(newPrompt)).toBe("R2");
  });

  it("code and plugin items are R3, from the DB kind or the draft kind", () => {
    const db = withParent();
    addItem(db, "tool@1", "code");
    const fromDb = diffReleases(db, P(db), child([...SAME, ["tool@1", "code"]]));
    expect(classifyRisk(fromDb)).toBe("R3");
    const fromDraft = diffReleases(db, P(db), child([...SAME, ["ext@1", "plugin"]]));
    expect(classifyRisk(fromDraft)).toBe("R3");
    const odd = diffReleases(db, P(db), child([...SAME, ["x@1", "binary"]]));
    expect(classifyRisk(odd)).toBe("UNKNOWN");
    expect(() => diffReleases(db, P(db), child([...SAME, ["tool@1", "reference"]]))).toThrow(/kind/);
  });

  it("a revoked item is rejected", () => {
    const db = withParent();
    addItem(db, "s2@1", "skill", "revoked");
    expect(() => diffReleases(db, P(db), child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1" }))).toThrow(/revoked/);
    expect(() => createRelease(db, draft("x", {}, [["s2@1", "skill"]]), DATA)).toThrow(/revoked/);
  });

  it("a dropped item is a bounds reduction; a changed approved lesson is a workflow choice", () => {
    const db = withParent();
    addItem(db, "les@1", "lesson");
    expect(kinds(diffReleases(db, P(db), child([["s1@1", "skill"]])))).toContain("context_bounds");
    const withLesson = diffReleases(db, P(db), child([...SAME, ["les@1", "lesson"]], { lesson: "les@1" }));
    expect(kinds(withLesson)).toEqual(expect.arrayContaining(["approved_fragment", "workflow_choice"]));
    expect(classifyRisk(withLesson)).toBe("R1");
  });

  // ---- round 2: the gate is bound to the draft's own cell and the DB-held parent -------------------
  it("G-1 probe C: moving the draft to another cell with a skill switch is never R0/R1", () => {
    const db = withParent();
    const moved = child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1" }, "OTHER-CELL");
    expect(["R3", "UNKNOWN"]).toContain(risk(db, moved));
    const id2 = { ...OFFICE, templateRevision: 2 };
    registerCell(db, cellKey(id2), id2);
    const registered = child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1" }, cellKey(id2));
    expect(risk(db, registered)).toBe("R3");
  });

  it("G-1: a draft in an unregistered cell, or whose manifest mismatches its cell identity, is held", () => {
    const db = withParent();
    expect(risk(db, child(SAME, { active: ["read"] }, "UNREGISTERED"))).not.toMatch(/^R[01]$/);
    const idX = { ...OFFICE, language: "fr" };
    registerCell(db, cellKey(idX), idX);
    expect(risk(db, child(SAME, { active: ["read"] }, cellKey(idX)))).toBe("R3"); // cell change
  });

  it("G-1: a child classified against a held/rejected wider parent, or a parent that is not the DB parent, is UNKNOWN", () => {
    const db = withParent();
    const wide = draft("wide", { active: ["read", "write", "edit", "grep", "find"] });
    create(db, DATA, wide);
    setReleaseStatus(db, wide.digest, "held", "test", []);
    const narrow = child(SAME, { active: ["read"] }, OFFICE_CELL, wide.digest);
    expect(classifyRisk(diffReleases(db, getRelease(db, wide.digest)!, narrow))).toBe("UNKNOWN");
    // Caller passes the genuine stable parent but the draft names a different parent.
    expect(risk(db, narrow)).toBe("UNKNOWN");
    // Draft names the stable parent but the caller passes the wide one.
    expect(classifyRisk(diffReleases(db, getRelease(db, wide.digest)!, child(SAME, { active: ["read"] })))).toBe("UNKNOWN");
    expect(risk(db, child(SAME, { active: ["read"] }, OFFICE_CELL, "no-such-parent"))).toBe("UNKNOWN");
  });

  it("G-1: createRelease computes the risk class itself against the DB parent and rejects a manifest that mismatches its cell", () => {
    const db = withParent();
    const wide = draft("wide2", { active: ["read", "write", "edit", "grep"] }, SAME, OFFICE_CELL, curParent);
    expect(create(db, DATA, wide).riskClass).toBe("UNKNOWN"); // caller said R1
    const bad = draft("badimg", { image: "other" });
    expect(() => create(db, DATA, bad)).toThrow(/cell/);
    expect(() => create(db, DATA, draft("nocell", {}, SAME, "UNREGISTERED"))).toThrow(/cell/);
  });

  it("G-2: the classified manifest must be the launching package; item hashes must match the catalog", () => {
    const db = withParent();
    // digest that is not the hash of the manifest
    const forged = { ...draft("forged"), digest: "f".repeat(64) };
    expect(() => create(db, DATA, forged)).toThrow(/digest|manifest/);
    // package on disk differs from the draft's manifest
    const ok = draft("ondisk");
    create(db, DATA, ok);
    const other = { ...draft("ondisk-2"), digest: ok.digest };
    expect(() => createRelease(db, other, DATA)).toThrow(/manifest/);
    // item hash differs from the catalog row
    const d = draft("badsha");
    const badItems = { ...d, items: d.items.map((i) => ({ ...i, sha256: sha("evil") })) };
    expect(() => create(db, DATA, badItems)).toThrow(/sha256/);
    // item file missing from the package
    const missing = draft("missing", { release: "missing2" });
    create(db, DATA, missing); // writes the full package
    const gone = join(DATA, "packages", missing.digest, "items", `${missing.items[0]!.sha256}.md`);
    rmSync(gone);
    db.prepare("DELETE FROM achl_release WHERE digest = ?").run(missing.digest);
    expect(() => createRelease(db, missing, DATA)).toThrow(/package item missing/);
  });

  it("r3-1: a root draft into a cell with a stable deployment is stored UNKNOWN, whatever riskClass it claims", () => {
    const db = withParent();
    const root = { ...draft("sneaky", { active: ["read", "write", "edit", "grep", "bash"] }), riskClass: "R0" as RiskClass };
    expect(create(db, DATA, root).riskClass).toBe("UNKNOWN");
  });

  it("r3-2: diff runs against the DB parent, not caller-forged parent content", () => {
    const db = withParent();
    const forged = { ...P(db), manifest: manifest({ release: "parent", active: ["read", "write", "edit", "bash"] }) };
    const d = diffReleases(db, forged, child(SAME, { active: ["read", "write", "edit", "bash"] }));
    expect(kinds(d)).toContain("tool_expansion");
    expect(classifyRisk(d)).toBe("UNKNOWN");
  });

  it("m-1: a manifest role field must name an item of the same kind", () => {
    const db = withParent();
    const swapped = child([["base@1", "prompt"], ["s1@1", "skill"]], { skill: "base@1" });
    expect(kinds(diffReleases(db, P(db), swapped))).toContain("role_kind_mismatch");
    expect(risk(db, swapped)).toBe("UNKNOWN");
    const swapped2 = child(SAME, { prompt: "s1@1" });
    expect(risk(db, swapped2)).toBe("UNKNOWN");
  });

  it("m-4: an own __proto__ key in the manifest is unclassified", () => {
    const db = withParent();
    const m = JSON.parse(JSON.stringify(manifest({ release: "child" })).replace(/^\{/, '{"__proto__":{},')) as PackageManifest;
    const c = { ...child(SAME), manifest: m };
    expect(Object.hasOwn(m, "__proto__")).toBe(true);
    expect(kinds(diffReleases(db, P(db), c))).toContain("unclassified_manifest_field");
    expect(risk(db, c)).toBe("UNKNOWN");
  });
});

describe("cellKey", () => {
  const base = { scope: RELEASE_SCOPE, family: "lab_legal", templateRevision: 1, language: "en", profile: "production", image: "img", policy: "p" };
  it("is 32 hex characters and changes with any identity field", () => {
    const key = cellKey(base);
    expect(key).toMatch(/^[0-9a-f]{32}$/);
    expect(cellKey({ ...base })).toBe(key);
    expect(cellKey({ ...base, profile: "local" })).not.toBe(key);
  });
});

describe("releases", () => {
  const status = (db: DatabaseSync, id: string): string =>
    (db.prepare("SELECT status FROM achl_catalog_item WHERE scope = ? AND item_ref = ?").get(RELEASE_SCOPE, id) as { status: string }).status;

  it("uses the shared scope local for releases, deployments and the catalog", () => {
    expect(RELEASE_SCOPE).toBe("local");
    const db = catalogDb();
    const d = draft("rel-a");
    create(db, DATA, d);
    casDeployment(db, OFFICE_CELL, 0, { stableDigest: d.digest });
    const scopes = (t: string) => (db.prepare(`SELECT DISTINCT scope FROM ${t}`).all() as { scope: string }[]).map((r) => r.scope);
    expect(scopes("achl_release")).toEqual(["local"]);
    expect(scopes("achl_deployment")).toEqual(["local"]);
    expect(scopes("achl_catalog_item")).toEqual(["local"]);
  });

  it("revoking suspends live releases that reference the item, leaves held/rejected/others alone, and revokes the catalog row", () => {
    const db = catalogDb();
    addItem(db, "other@1", "skill");
    const specs: Array<[string, Array<[string, string]>, Partial<PackageManifest>]> = [
      ["rel-a", [["base@1", "prompt"], ["s1@1", "skill"]], {}],
      ["rel-held", [["s1@1", "skill"]], {}],
      ["rel-rej", [["s1@1", "skill"]], {}],
      ["rel-b", [["other@1", "skill"]], { skill: "other@1" }],
      ["rel-cand", [["s1@1", "skill"]], {}],
    ];
    const dg: Record<string, string> = {};
    for (const [n, ids, m] of specs) {
      const d = draft(n, m, ids);
      create(db, DATA, d);
      dg[n] = d.digest;
    }
    setReleaseStatus(db, dg["rel-a"], "stable", "test", []);
    setReleaseStatus(db, dg["rel-b"], "stable", "test", []);
    setReleaseStatus(db, dg["rel-held"], "held", "test", []);
    setReleaseStatus(db, dg["rel-rej"], "rejected", "test", []);

    revokeItem(db, "s1@1");

    expect(status(db, "s1@1")).toBe("revoked");
    expect(getRelease(db, dg["rel-a"])?.status).toBe("suspended");
    expect(getRelease(db, dg["rel-cand"])?.status).toBe("suspended");
    expect(getRelease(db, dg["rel-held"])?.status).toBe("held");
    expect(getRelease(db, dg["rel-rej"])?.status).toBe("rejected");
    expect(getRelease(db, dg["rel-b"])?.status).toBe("stable");
  });

  it("concurrent promote: two casDeployment calls with the same expectedRevision leave exactly one ok", () => {
    const db = openDb();
    const first = casDeployment(db, "cell-a", 0, { stableDigest: "d1" });
    const second = casDeployment(db, "cell-a", 0, { stableDigest: "d2" });
    expect([first, second].filter((r) => r.ok)).toEqual([{ ok: true, revision: 1 }]);
    expect(second).toEqual({ ok: false, conflict: true });
    expect(casDeployment(db, "cell-a", 1, { percent: 5 })).toEqual({ ok: true, revision: 2 });
  });

  it("casDeployment rejects unknown patch keys by name", () => {
    const db = openDb();
    expect(() => casDeployment(db, "cell-a", 0, { revision: 99 } as never)).toThrow(/unknown deployment column: revision/);
    expect(() => casDeployment(db, "cell-a", 0, { "stable_digest = 'x', percent": 1 } as never)).toThrow(/unknown deployment column/);
    expect(() => casDeployment(db, "cell-a", 0, { toString: 1 } as never)).toThrow(/unknown deployment column: toString/);
  });
});

describe("finalDecision precedence", () => {
  const eligible: EvidenceDecision = {
    decision: "eligible",
    policyValid: true,
    evidenceSource: "official_and_internal",
    reasonCodes: ["QUALIFIED_OFFICIAL_AND_INTERNAL"],
  };

  it("policy-invalid + R3 gives hold", () => {
    const out = finalDecision("R3", { ...eligible, policyValid: false, decision: "hold", evidenceSource: "none", reasonCodes: ["POLICY_MISSING_OR_CONFLICTING"] });
    expect(out.decision).toBe("hold");
    expect(out.allowAutoPackage).toBe(false);
  });
  it("R3 with eligible evidence gives reject", () => {
    const out = finalDecision("R3", eligible);
    expect(out.decision).toBe("reject");
    expect(out.reasonCodes).toContain("R3_NO_ACHL_PACKAGE");
    expect(out.evidenceSource).toBe("none");
  });
  it("R2 with eligible evidence gives review", () => {
    expect(finalDecision("R2", eligible).decision).toBe("review");
  });
  it("R1 with eligible evidence is eligible and auto-packageable with official coverage", () => {
    expect(finalDecision("R1", eligible)).toMatchObject({ decision: "eligible", allowAutoPackage: true, officialCoverageContributed: true });
  });
  it("UNKNOWN gives hold with UNKNOWN_DIFF_HOLD", () => {
    const out = finalDecision("UNKNOWN", eligible);
    expect(out.decision).toBe("hold");
    expect(out.reasonCodes).toContain("UNKNOWN_DIFF_HOLD");
    expect(out.evidenceSource).toBe("none");
  });
  it("non-eligible evidence with R1 passes the evidence decision through and never auto-packages", () => {
    for (const decision of ["hold", "reject"] as const) {
      const out = finalDecision("R1", { ...eligible, decision, reasonCodes: ["X"] });
      expect(out).toMatchObject({ decision, allowAutoPackage: false, officialCoverageContributed: false });
    }
  });
  it("internal_only evidence is eligible without official coverage", () => {
    expect(finalDecision("R1", { ...eligible, evidenceSource: "internal_only" })).toMatchObject({
      decision: "eligible",
      allowAutoPackage: true,
      officialCoverageContributed: false,
    });
  });
});

describe("storeFragment", () => {
  it("writes data/catalog/<sha256>, is idempotent, leaves no temp files and refuses a corrupt blob", () => {
    const dataDir = tmp();
    const bytes = Buffer.from("fragment text", "utf8");
    const sha = createHash("sha256").update(bytes).digest("hex");
    expect(storeFragment(dataDir, bytes)).toBe(sha);
    expect(storeFragment(dataDir, bytes)).toBe(sha);
    expect(readFileSync(join(dataDir, "catalog", sha))).toEqual(bytes);
    expect(readdirSync(join(dataDir, "catalog"))).toEqual([sha]);
    writeFileSync(join(dataDir, "catalog", sha), "tampered");
    expect(() => storeFragment(dataDir, bytes)).toThrow(/corrupt/);
  });
});

describe("seed baseline releases", () => {
  const ENV = { image: loadSettings({ AGENT_OPERATOR_TOKEN: "t".repeat(32), AGENT_MASTER_KEY_B64: Buffer.alloc(32, 1).toString("base64") } as NodeJS.ProcessEnv).achlImage, profile: "prov-1/m1@1" };
  const templates = (JSON.parse(readFileSync(join(SEED_ROOT, "templates.json"), "utf8")) as { templates: Template[] }).templates;

  it("seed tool lists and limits: narrowed within the template ceiling, only Rust-accepted tools", () => {
    for (const t of templates) {
      const tools = SEED_TOOLS[t.family];
      expect(tools.full.every((x) => ACCEPTED_TOOLS.includes(x))).toBe(true);
      expect(tools.narrowed.length).toBeLessThan(tools.full.length);
      expect(tools.narrowed.every((x) => t.toolCeiling.includes(x))).toBe(true);
      expect(tools.full.every((x) => t.toolCeiling.includes(x))).toBe(true);
      const l = SEED_LIMITS[t.family];
      expect(l.turns).toBeGreaterThan(0);
      expect(l.repairs === 0 || l.repairs === 1).toBe(true);
      expect(l.delegates).toBe(0);
    }
  });

  it("fresh DB + seedAchl + seedBaselineReleases: every seed cell resolves to a stable release; idempotent; blobs verified", () => {
    const db = openDb();
    const dataDir = tmp();
    seedAchl(db, SEED_ROOT);
    seedBaselineReleases(db, dataDir, ENV, SEED_ROOT);
    seedBaselineReleases(db, dataDir, ENV, SEED_ROOT);
    expect(templates).toHaveLength(FAMILIES.length);
    for (const t of templates) {
      const cell = cellKey(seedCellIdentity(t, ENV));
      const res = resolveRelease(db, cell, "run-1");
      expect(res).toMatchObject({ arm: "stable", revision: 1 });
      const digest = (res as { digest: string }).digest;
      expect(getRelease(db, digest)).toMatchObject({ status: "stable", cell });
      expect(existsSync(join(dataDir, "packages", digest, "manifest.json"))).toBe(true);
    }
    const rels = db.prepare("SELECT COUNT(*) AS n FROM achl_release").get() as { n: number };
    expect(rels.n).toBe(templates.length);
    const blobs = readdirSync(join(dataDir, "catalog"));
    expect(blobs).toHaveLength(SEED_CATALOG.length);
    for (const b of blobs) expect(createHash("sha256").update(readFileSync(join(dataDir, "catalog", b))).digest("hex")).toBe(b);
  });

  it("N-1: a cell key built from Settings.achlImage + the shared profile/policy resolves on a fresh DB", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    seedBaselineReleases(db, tmp(), ENV, SEED_ROOT);
    expect(ENV.image).toBe("agent-sample-achl:local");
    for (const t of templates) {
      const key = cellKey({ scope: RELEASE_SCOPE, family: t.family, templateRevision: t.revision, language: t.language, profile: ENV.profile, image: ENV.image, policy: ACHL_POLICY });
      expect(resolveRelease(db, key, "run-1")).toMatchObject({ arm: "stable" });
      const rel = getRelease(db, (resolveRelease(db, key, "run-1") as { digest: string }).digest)!;
      expect(rel.manifest).toMatchObject({ image: ENV.image, profile: ENV.profile, policy: ACHL_POLICY });
    }
    const other = { image: "achl-image:1", profile: ENV.profile };
    expect(cellKey(seedCellIdentity(templates[0], other))).not.toBe(cellKey(seedCellIdentity(templates[0], ENV)));
  });

  it("without an explicit profile every qualified route seeds its own cells; with none nothing is seeded", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    db.exec("CREATE TABLE providers (id TEXT PRIMARY KEY, name TEXT, base_url TEXT, model TEXT NOT NULL, created_at INTEGER)");
    db.prepare("INSERT INTO providers(id, name, base_url, model, created_at) VALUES ('pa', 'a', 'http://x', 'ma', 0), ('pb', 'b', 'http://x', 'mb', 0)").run();
    const cells = () => (db.prepare("SELECT COUNT(*) AS n FROM achl_deployment").get() as { n: number }).n;
    seedBaselineReleases(db, tmp(), { image: ENV.image }, SEED_ROOT);
    expect(cells()).toBe(0);
    const route = db.prepare("INSERT INTO achl_route(scope, provider_id, route_revision, capabilities, local_only, region, token_bound, qualification) VALUES ('local', ?, ?, '[]', 0, 'local', 1, ?)");
    route.run("pa", 1, "live-qualified");
    route.run("pb", 1, "live-qualified");
    route.run("pb", 2, "unqualified"); // latest revision of pb is not qualified
    seedBaselineReleases(db, tmp(), { image: ENV.image }, SEED_ROOT);
    expect(cells()).toBe(templates.length);
    expect(qualifiedRoutes(db).map((r) => r.profile)).toEqual(["pa/ma@1"]);
    route.run("pb", 3, "live-qualified");
    seedBaselineReleases(db, tmp(), { image: ENV.image }, SEED_ROOT);
    expect(cells()).toBe(templates.length * 2);
    const ident = getCellIdentity(db, cellKey(seedCellIdentity(templates[0], { image: ENV.image, profile: "pb/mb@3" })))!;
    expect(cellSolver(db, cellKey(ident))).toBe("pb");
    expect(cellSolver(db, cellKey({ ...ident, profile: "pb/mb@2" }))).toBeNull();
  });

  it("an approved alternative-skill / narrowed-tools arm built from the seed diffs as R0/R1", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    seedBaselineReleases(db, tmp(), ENV, SEED_ROOT);
    const t = templates.find((x) => x.family === "workbuddy_office")!;
    const dep = db.prepare("SELECT stable_digest FROM achl_deployment WHERE cell = ?").get(cellKey(seedCellIdentity(t, ENV))) as { stable_digest: string };
    const parent = getRelease(db, dep.stable_digest)!;
    const alt = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "skill" && e.ref !== parent.manifest.skill)!;
    const ids: Array<[string, string]> = [[parent.manifest.prompt, "prompt"], [alt.ref, "skill"]];
    const d = diffReleases(db, parent, child(ids, { ...parent.manifest, skill: alt.ref, active: SEED_TOOLS[t.family].narrowed }, cellKey(seedCellIdentity(t, ENV)), parent.digest));
    expect(["R0", "R1"]).toContain(classifyRisk(d));
  });

  it("seedBaselineReleases refuses a seed fragment whose bytes differ from the catalog row", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    db.prepare("UPDATE achl_catalog_item SET sha256 = 'bad' WHERE item_ref = ?").run(SEED_CATALOG[0].ref);
    expect(() => seedBaselineReleases(db, tmp(), ENV, SEED_ROOT)).toThrow(/sha256/);
  });
});

describe("release status goes only through the state machine", () => {
  const rows = (db: DatabaseSync): number => (db.prepare("SELECT COUNT(*) AS n FROM achl_audit").get() as { n: number }).n;
  const statusOf = (db: DatabaseSync, d: string): string => (db.prepare("SELECT status FROM achl_release WHERE digest = ?").get(d) as { status: string }).status;
  function held(): { db: DatabaseSync; d: string } {
    const db = catalogDb();
    const d = draft("h");
    create(db, DATA, d);
    setReleaseStatus(db, d.digest, "held", "test", []);
    return { db, d: d.digest };
  }

  it("held -> candidate / review is refused: status and audit unchanged", () => {
    const { db, d } = held();
    const before = rows(db);
    for (const to of ["candidate", "review"] as const) expect(() => setReleaseStatus(db, d, to, "test", [])).toThrow(/illegal release transition: held -> /);
    expect(statusOf(db, d)).toBe("held");
    expect(rows(db)).toBe(before);
  });

  it("an illegal transition throws and writes nothing", () => {
    const db = catalogDb();
    const d = draft("r");
    create(db, DATA, d);
    setReleaseStatus(db, d.digest, "rejected", "test", []);
    const before = rows(db);
    expect(() => setReleaseStatus(db, d.digest, "stable", "test", [])).toThrow(/illegal release transition/);
    expect(statusOf(db, d.digest)).toBe("rejected");
    expect(rows(db)).toBe(before);
  });

  it("revokeItem and reactivateRelease write exactly one audit row per release moved", () => {
    const db = catalogDb();
    const d = draft("v");
    create(db, DATA, d);
    const before = rows(db);
    revokeItem(db, "s1@1");
    expect(statusOf(db, d.digest)).toBe("suspended");
    expect(rows(db) - before).toBe(1);
    addItem(db, "s1@1", "skill"); // item re-approved, so the release is servable again
    reactivateRelease(db, d.digest, "admin");
    expect(statusOf(db, d.digest)).toBe("review");
    expect(rows(db) - before).toBe(2);
  });
});
