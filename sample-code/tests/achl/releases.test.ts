import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import type { PackageManifest } from "../../app/achl/packages.js";
import {
  casDeployment,
  cellKey,
  classifyRisk,
  createRelease,
  diffReleases,
  finalDecision,
  getRelease,
  revokeItem,
  setReleaseStatus,
  type DiffEntry,
  type EvidenceDecision,
  type ReleaseDraft,
  type RiskClass,
} from "../../app/achl/releases.js";
import type { DatabaseSync } from "node:sqlite";

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
function openDb(): DatabaseSync {
  const dir = mkdtempSync(join(tmpdir(), "achl-rel-"));
  dirs.push(dir);
  return openAchlDb(join(dir, "achl.db"));
}

function manifest(over: Partial<PackageManifest> = {}): PackageManifest {
  return {
    schema: 1,
    release: "r",
    family: "workbuddy_office",
    profile: "production",
    image: "img",
    policy: "p",
    prompt: "base",
    skill: "s1@1",
    active: ["read", "write", "edit"],
    deferred: [],
    checks: [],
    limits: { turns: 10, repairs: 1, delegates: 0 },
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
      { id: "base@1", kind: "prompt", approved: true },
      { id: "s1@1", kind: "skill", approved: true },
    ],
    riskClass: "R1",
    ...over,
  };
}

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
  it("maps a narrowed tool list and an approved skill switch to R0/R1 and an expansion to UNKNOWN", () => {
    const db = openDb();
    try {
    const parent = createRelease(db, draft("parent"));
    const narrowed = diffReleases(parent, draft("child", {
      manifest: manifest({ skill: "s2@1", active: ["read"] }),
      itemIds: ["base@1", "s2@1"],
      items: [
        { id: "base@1", kind: "prompt", approved: true },
        { id: "s2@1", kind: "skill", approved: true },
      ],
    }));
    expect(classifyRisk(narrowed)).toBe("R1");
    expect(narrowed.map((e) => e.kind)).toContain("visibility_reduction");
    expect(narrowed.map((e) => e.kind)).toContain("workflow_choice");

    const widened = diffReleases(parent, draft("child2", { manifest: manifest({ active: ["read", "bash"] }) }));
    expect(classifyRisk(widened)).toBe("UNKNOWN");
    } finally {
      db.close();
    }
  });
});

describe("cellKey", () => {
  const base = { scope: "default", family: "lab_legal", templateRevision: 1, language: "en", profile: "production", image: "img", policy: "p" };
  it("is 32 hex characters and changes with any identity field", () => {
    const key = cellKey(base);
    expect(key).toMatch(/^[0-9a-f]{32}$/);
    expect(cellKey({ ...base })).toBe(key);
    expect(cellKey({ ...base, profile: "local" })).not.toBe(key);
  });
});

describe("releases", () => {
  it("revoking an item suspends every release that references it and leaves others alone", () => {
    const db = openDb();
    createRelease(db, draft("rel-a"));
    setReleaseStatus(db, "rel-a", "stable", "test", []);
    createRelease(db, draft("rel-b", { itemIds: ["other@1"], items: [] }));
    setReleaseStatus(db, "rel-b", "stable", "test", []);

    revokeItem(db, "s1@1");

    expect(getRelease(db, "rel-a")?.status).toBe("suspended");
    expect(getRelease(db, "rel-b")?.status).toBe("stable");
    db.close();
  });

  it("concurrent promote: two casDeployment calls with the same expectedRevision leave exactly one ok", () => {
    const db = openDb();
    const first = casDeployment(db, "cell-a", 0, { stableDigest: "d1" });
    const second = casDeployment(db, "cell-a", 0, { stableDigest: "d2" });
    const oks = [first, second].filter((r) => r.ok);
    expect(oks).toEqual([{ ok: true, revision: 1 }]);
    expect(second).toEqual({ ok: false, conflict: true });
    expect(casDeployment(db, "cell-a", 1, { percent: 5 })).toEqual({ ok: true, revision: 2 });
    db.close();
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
    const out = finalDecision("R1", eligible);
    expect(out).toMatchObject({ decision: "eligible", allowAutoPackage: true, officialCoverageContributed: true });
  });

  it("UNKNOWN gives hold with UNKNOWN_DIFF_HOLD", () => {
    const out = finalDecision("UNKNOWN", eligible);
    expect(out.decision).toBe("hold");
    expect(out.reasonCodes).toContain("UNKNOWN_DIFF_HOLD");
  });
});
