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
  revokeItem,
  seedBaselineReleases,
  seedCellIdentity,
  setReleaseStatus,
  storeFragment,
  type DiffEntry,
  type EvidenceDecision,
  type ReleaseDraft,
  type RiskClass,
} from "../../app/achl/releases.js";
import { FAMILIES, SEED_CATALOG, type Template } from "../../app/achl/templates.js";
import { resolveRelease } from "../../app/achl/resolve.js";
import type { DatabaseSync } from "node:sqlite";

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
function openDb(): DatabaseSync {
  const db = openAchlDb(join(tmp(), "achl.db"));
  dbs.push(db);
  return db;
}
function addItem(db: DatabaseSync, id: string, kind: string, status = "approved"): void {
  db.prepare(
    "INSERT OR REPLACE INTO achl_catalog_item(scope, item_ref, kind, sha256, bytes, profile, language, triggers, status, origin_study) VALUES (?, ?, ?, 'x', 1, 'any', 'en', '[]', ?, NULL)",
  ).run(RELEASE_SCOPE, id, kind, status);
}
function catalogDb(): DatabaseSync {
  const db = openDb();
  addItem(db, "base@1", "prompt");
  addItem(db, "s1@1", "skill");
  addItem(db, "s2@1", "skill");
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
function draft(digest: string, over: Partial<ReleaseDraft> = {}): ReleaseDraft {
  return {
    digest,
    parent: null,
    cell: "cell-a",
    manifest: manifest(),
    itemIds: ["base@1", "s1@1"],
    items: [
      { id: "base@1", kind: "prompt" },
      { id: "s1@1", kind: "skill" },
    ],
    riskClass: "R1",
    ...over,
  };
}
// Child draft with a consistent items/itemIds pair.
function child(ids: Array<[string, string]>, m: Partial<PackageManifest> = {}): ReleaseDraft {
  return draft("child", { manifest: manifest(m), itemIds: ids.map(([id]) => id), items: ids.map(([id, kind]) => ({ id, kind })) });
}
const SAME: Array<[string, string]> = [["base@1", "prompt"], ["s1@1", "skill"]];
const kinds = (d: DiffEntry[]): string[] => d.map((e) => e.kind);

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
  const risk = (db: DatabaseSync, c: ReleaseDraft): RiskClass => classifyRisk(diffReleases(db, getRelease(db, "parent")!, c));
  function withParent(): DatabaseSync {
    const db = catalogDb();
    createRelease(db, draft("parent"));
    return db;
  }

  it("maps a narrowed tool list plus an approved skill switch to R1 and a tool addition to UNKNOWN", () => {
    const db = withParent();
    const d = diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1", active: ["read"] }));
    expect(classifyRisk(d)).toBe("R1");
    expect(kinds(d)).toEqual(expect.arrayContaining(["visibility_reduction", "workflow_choice", "approved_fragment"]));
    expect(risk(db, child(SAME, { active: ["read", "write", "edit", "bash"] }))).toBe("UNKNOWN");
  });

  it("reviewer probe 1: bash added to deferred, checks emptied, skill switched is never R0/R1", () => {
    const db = withParent();
    const d = diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1", deferred: ["bash"], checks: [] }));
    expect(kinds(d)).toEqual(expect.arrayContaining(["tool_expansion", "checks_removed"]));
    expect(["UNKNOWN", "R3"]).toContain(classifyRisk(d));
  });

  it("reviewer probe 2: skill switched to an id outside the item set is UNKNOWN, and items/itemIds mismatch is rejected", () => {
    const db = withParent();
    const d = diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"]], { skill: "evil@1", active: ["read"] }));
    expect(kinds(d)).toContain("unresolved_item_ref");
    expect(classifyRisk(d)).toBe("UNKNOWN");
    const mismatched = draft("child", { manifest: manifest({ skill: "s2@1" }), itemIds: ["base@1", "s2@1"], items: [] });
    expect(() => diffReleases(db, getRelease(db, "parent")!, mismatched)).toThrow(/items and itemIds differ/);
    expect(() => createRelease(db, mismatched)).toThrow(/items and itemIds differ/);
  });

  it.each([
    ["new deferred tool", { deferred: ["grep", "bash"] }],
    ["tool moved deferred -> active", { active: ["read", "write", "edit", "grep"], deferred: [] }],
  ])("%s is tool_expansion", (_n, m) => {
    const db = openDb();
    addItem(db, "base@1", "prompt");
    addItem(db, "s1@1", "skill");
    createRelease(db, draft("parent", { manifest: manifest({ deferred: ["grep"] }) }));
    const d = diffReleases(db, getRelease(db, "parent")!, child(SAME, m));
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
    const d = diffReleases(db, getRelease(db, "parent")!, child(SAME, { limits }));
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
    expect(diffReleases(db, getRelease(db, "parent")!, child(SAME))).toEqual([]);
  });

  it("approval comes from the DB, not the caller: unapproved or unknown items are novel text (R2)", () => {
    const db = withParent();
    addItem(db, "pending-skill@1", "skill", "pending");
    const pending = diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"], ["pending-skill@1", "skill"]], { skill: "pending-skill@1" }));
    expect(kinds(pending)).toContain("novel_text");
    expect(classifyRisk(pending)).toBe("R2");
    const unknown = diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"], ["ghost@1", "skill"]], { skill: "ghost@1" }));
    expect(classifyRisk(unknown)).toBe("R2");
    const newPrompt = diffReleases(db, getRelease(db, "parent")!, child([["fresh@1", "prompt"], ["s1@1", "skill"]], { prompt: "fresh@1" }));
    expect(kinds(newPrompt)).toContain("new_prompt");
    expect(classifyRisk(newPrompt)).toBe("R2");
  });

  it("code and plugin items are R3, from the DB kind or the draft kind", () => {
    const db = withParent();
    addItem(db, "tool@1", "code");
    const fromDb = diffReleases(db, getRelease(db, "parent")!, child([...SAME, ["tool@1", "code"]]));
    expect(classifyRisk(fromDb)).toBe("R3");
    const fromDraft = diffReleases(db, getRelease(db, "parent")!, child([...SAME, ["ext@1", "plugin"]]));
    expect(classifyRisk(fromDraft)).toBe("R3");
    const odd = diffReleases(db, getRelease(db, "parent")!, child([...SAME, ["x@1", "binary"]]));
    expect(classifyRisk(odd)).toBe("UNKNOWN");
    expect(() => diffReleases(db, getRelease(db, "parent")!, child([...SAME, ["tool@1", "reference"]]))).toThrow(/kind/);
  });

  it("a revoked item is rejected", () => {
    const db = withParent();
    addItem(db, "s2@1", "skill", "revoked");
    expect(() => diffReleases(db, getRelease(db, "parent")!, child([["base@1", "prompt"], ["s2@1", "skill"]], { skill: "s2@1" }))).toThrow(/revoked/);
    expect(() => createRelease(db, draft("x", { itemIds: ["s2@1"], items: [{ id: "s2@1", kind: "skill" }] }))).toThrow(/revoked/);
  });

  it("a dropped item is a bounds reduction; a changed approved lesson is a workflow choice", () => {
    const db = withParent();
    addItem(db, "les@1", "lesson");
    expect(kinds(diffReleases(db, getRelease(db, "parent")!, child([["s1@1", "skill"]])))).toContain("context_bounds");
    const withLesson = diffReleases(db, getRelease(db, "parent")!, child([...SAME, ["les@1", "lesson"]], { lesson: "les@1" }));
    expect(kinds(withLesson)).toEqual(expect.arrayContaining(["approved_fragment", "workflow_choice"]));
    expect(classifyRisk(withLesson)).toBe("R1");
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
    createRelease(db, draft("rel-a"));
    casDeployment(db, "cell-a", 0, { stableDigest: "rel-a" });
    const scopes = (t: string) => (db.prepare(`SELECT DISTINCT scope FROM ${t}`).all() as { scope: string }[]).map((r) => r.scope);
    expect(scopes("achl_release")).toEqual(["local"]);
    expect(scopes("achl_deployment")).toEqual(["local"]);
    expect(scopes("achl_catalog_item")).toEqual(["local"]);
  });

  it("revoking suspends live releases that reference the item, leaves held/rejected/others alone, and revokes the catalog row", () => {
    const db = catalogDb();
    addItem(db, "other@1", "skill");
    const specs: Array<[string, string[]]> = [
      ["rel-a", ["base@1", "s1@1"]],
      ["rel-held", ["s1@1"]],
      ["rel-rej", ["s1@1"]],
      ["rel-b", ["other@1"]],
      ["rel-cand", ["s1@1"]],
    ];
    for (const [d, ids] of specs) {
      createRelease(db, draft(d, { itemIds: ids, items: ids.map((id) => ({ id, kind: id.startsWith("base") ? "prompt" : "skill" })) }));
    }
    setReleaseStatus(db, "rel-a", "stable", "test", []);
    setReleaseStatus(db, "rel-b", "stable", "test", []);
    setReleaseStatus(db, "rel-held", "held", "test", []);
    setReleaseStatus(db, "rel-rej", "rejected", "test", []);

    revokeItem(db, "s1@1");

    expect(status(db, "s1@1")).toBe("revoked");
    expect(getRelease(db, "rel-a")?.status).toBe("suspended");
    expect(getRelease(db, "rel-cand")?.status).toBe("suspended");
    expect(getRelease(db, "rel-held")?.status).toBe("held");
    expect(getRelease(db, "rel-rej")?.status).toBe("rejected");
    expect(getRelease(db, "rel-b")?.status).toBe("stable");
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
    seedBaselineReleases(db, dataDir, SEED_ROOT);
    seedBaselineReleases(db, dataDir, SEED_ROOT);
    expect(templates).toHaveLength(FAMILIES.length);
    for (const t of templates) {
      const cell = cellKey(seedCellIdentity(t));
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

  it("an approved alternative-skill / narrowed-tools arm built from the seed diffs as R0/R1", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    seedBaselineReleases(db, tmp(), SEED_ROOT);
    const t = templates.find((x) => x.family === "workbuddy_office")!;
    const dep = db.prepare("SELECT stable_digest FROM achl_deployment WHERE cell = ?").get(cellKey(seedCellIdentity(t))) as { stable_digest: string };
    const parent = getRelease(db, dep.stable_digest)!;
    const alt = SEED_CATALOG.find((e) => e.family === t.family && e.kind === "skill" && e.ref !== parent.manifest.skill)!;
    const ids: Array<[string, string]> = [[parent.manifest.prompt, "prompt"], [alt.ref, "skill"]];
    const d = diffReleases(db, parent, child(ids, { ...parent.manifest, skill: alt.ref, active: SEED_TOOLS[t.family].narrowed }));
    expect(["R0", "R1"]).toContain(classifyRisk(d));
  });

  it("seedBaselineReleases refuses a seed fragment whose bytes differ from the catalog row", () => {
    const db = openDb();
    seedAchl(db, SEED_ROOT);
    db.prepare("UPDATE achl_catalog_item SET sha256 = 'bad' WHERE item_ref = ?").run(SEED_CATALOG[0].ref);
    expect(() => seedBaselineReleases(db, tmp(), SEED_ROOT)).toThrow(/sha256/);
  });
});
