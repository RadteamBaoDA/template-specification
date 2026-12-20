import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { openAchlDb } from "../../app/achl/db.js";
import { SEED_FIXTURE_COUNT, generateFixtures, generateVariants, listFixtures, seedAchl } from "../../app/achl/fixtures.js";
import { CHECK_CODES, FAMILIES, SEED_CATALOG, type Family } from "../../app/achl/templates.js";
// Node-only .mjs module without type declarations: loaded dynamically to keep typecheck strict.
const checksPath = fileURLToPath(new URL("../../../rust-lightweight-agent/benchmarks/achl/checks.mjs", import.meta.url));
const checks = (await import(checksPath)) as {
  loadFixtures: () => { fixtures: { id: string; template: object; requiredChecks: string[]; expected: Record<string, { verdict: string; errorCode: string | null }>; files: Record<string, string> }[] };
  materializeFixture: (f: { files: Record<string, string> }, dir: string) => string;
  runPublicChecks: (a: { template: object; snapshotDir: string; requiredCheckIds: string[]; env: object }) => Promise<{ results: { checkId: string; verdict: string; errorCode: string | null }[] }>;
};
const SEED_ROOT = fileURLToPath(new URL("../../achl-seed/", import.meta.url));
const SEEDS = Array.from({ length: 60 }, (_, i) => i + 1);
const SEEDED = Array.from({ length: SEED_FIXTURE_COUNT }, (_, i) => i + 1);

const dirs: string[] = [];
function tempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "achl-fix-"));
  dirs.push(dir);
  return dir;
}
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

describe("generateFixtures", () => {
  it("generates the same fixtures for the same seeds", () => {
    expect(generateFixtures("workbuddy_office", [1, 2])).toEqual(generateFixtures("workbuddy_office", [1, 2]));
  });

  it("never lets a group cross splits", () => {
    for (const family of FAMILIES) {
      const tasks = generateFixtures(family, SEEDS);
      const dev = new Set(tasks.filter((t) => t.split === "dev").map((t) => t.group));
      const holdout = new Set(tasks.filter((t) => t.split === "holdout").map((t) => t.group));
      for (const g of dev) expect(holdout.has(g)).toBe(false);
    }
  });

  it("no digest or agent-visible shape appears in both dev and holdout (seeded set)", () => {
    for (const family of FAMILIES) {
      const tasks = generateFixtures(family, SEEDED);
      const keys = (split: string, f: (t: (typeof tasks)[number]) => string) => new Set(tasks.filter((t) => t.split === split).map(f));
      const shape = (t: (typeof tasks)[number]) => JSON.stringify([t.prompt, t.inputs]);
      for (const f of [(t: (typeof tasks)[number]) => t.digest, shape, (t: (typeof tasks)[number]) => t.group]) {
        const holdout = keys("holdout", f);
        for (const k of keys("dev", f)) expect(holdout.has(k), family).toBe(false);
      }
    }
  });

  it("each family has ≥ 2 dev groups and ≥ 2 holdout groups (seeded set)", () => {
    for (const family of FAMILIES) {
      const tasks = generateFixtures(family, SEEDED);
      const groups = (split: string) => new Set(tasks.filter((t) => t.split === split).map((t) => t.group)).size;
      expect(groups("dev"), family).toBeGreaterThanOrEqual(2);
      expect(groups("holdout"), family).toBeGreaterThanOrEqual(2);
    }
  });

  it("office seeds include the hidden-refunds workbook and the derived-total counterexample", () => {
    const variants = generateVariants("workbuddy_office", SEEDED);
    const sheetsOf = (v: (typeof variants)[number]) =>
      (JSON.parse(v.task.inputs["source-sheets.json"]).sheets as { name: string; hidden: boolean; derived: boolean }[]);
    const hiddenRefunds = variants.some((v) => sheetsOf(v).some((s) => s.name === "Refunds" && s.hidden));
    const derivedCounterexample = variants.some(
      (v) =>
        sheetsOf(v).some((s) => s.name === "Summary" && s.derived) &&
        v.wrongs.some((w) => w.checkId === "office.coverage" && JSON.parse(w.files["workbook.json"]).claimedSources.includes("Summary")),
    );
    expect(hiddenRefunds).toBe(true);
    expect(derivedCounterexample).toBe(true);
  });

  it("every family has a wrong variant per required check it can fail (incl. code.tests, office.safety)", () => {
    const ids = (f: Family) => new Set(generateVariants(f, [1]).flatMap((v) => v.wrongs.map((w) => w.checkId)));
    expect(ids("workbuddy_code")).toEqual(new Set(["code.boundary", "code.tests"]));
    expect(ids("workbuddy_office")).toEqual(new Set(["office.coverage", "office.safety"]));
  });

  it("a fixture's checkTemplate passes checks.mjs on a correct answer and fails on a wrong one", async () => {
    for (const family of FAMILIES) {
      for (const v of generateVariants(family, [1, 2])) {
        const ref = await checks.runPublicChecks({
          template: v.task.checkTemplate as object,
          snapshotDir: checks.materializeFixture({ files: v.reference }, tempDir()),
          requiredCheckIds: v.task.requiredChecks,
          env: {},
        });
        expect(ref.results.map((r) => [r.checkId, r.verdict]), `${family} ${v.task.id} reference`).toEqual(
          v.task.requiredChecks.map((c) => [c, "pass"]),
        );
        for (const w of v.wrongs) {
          const wrong = await checks.runPublicChecks({
            template: v.task.checkTemplate as object,
            snapshotDir: checks.materializeFixture({ files: w.files }, tempDir()),
            requiredCheckIds: v.task.requiredChecks,
            env: {},
          });
          const hit = wrong.results.find((r) => r.checkId === w.checkId);
          expect(hit, `${family} ${v.task.id} wrong ${w.checkId}`).toMatchObject({ verdict: "fail", errorCode: CHECK_CODES.find((c) => c.checkId === w.checkId)?.code });
        }
      }
    }
  }, 120_000);

  it("the T10 calibration set still passes", async () => {
    for (const f of checks.loadFixtures().fixtures) {
      const out = await checks.runPublicChecks({
        template: f.template,
        snapshotDir: checks.materializeFixture(f, tempDir()),
        requiredCheckIds: f.requiredChecks,
        env: {},
      });
      for (const r of out.results) {
        expect(r.verdict, `${f.id} ${r.checkId}`).toBe(f.expected[r.checkId].verdict);
        expect(r.errorCode, `${f.id} ${r.checkId}`).toBe(f.expected[r.checkId].errorCode);
      }
    }
  }, 120_000);
});

describe("CHECK_CODES", () => {
  it("lists the eleven check codes in the fixed order", () => {
    expect(CHECK_CODES).toEqual([
      { checkId: "prof.artifacts", code: "PROF_MISSING_OUTPUT", order: 0 },
      { checkId: "prof.totals", code: "PROF_TOTAL_MISMATCH", order: 1 },
      { checkId: "legal.pinpoint", code: "LEGAL_SOURCE", order: 2 },
      { checkId: "office.safety", code: "OFFICE_HOSTILE", order: 3 },
      { checkId: "office.coverage", code: "OFFICE_COVERAGE", order: 4 },
      { checkId: "web.action", code: "WEB_ACTION", order: 5 },
      { checkId: "code.boundary", code: "CODE_REGRESSION", order: 6 },
      { checkId: "code.tests", code: "CODE_REGRESSION", order: 7 },
      { checkId: "legal.pinpoint_inputs", code: "LEGAL_SOURCE", order: 8 },
      { checkId: "web.load", code: "WEB_ACTION", order: 9 },
      { checkId: "code.tests_workspace", code: "CODE_REGRESSION", order: 10 },
    ]);
  });
});

describe("seedAchl", () => {
  it("loads templates, check codes, fixtures and catalog idempotently", () => {
    const db = openAchlDb(join(tempDir(), "achl.sqlite"));
    try {
      seedAchl(db, SEED_ROOT);
      seedAchl(db, SEED_ROOT);
      const count = (sql: string) => (db.prepare(sql).get() as { n: number }).n;
      expect(count("SELECT COUNT(*) n FROM achl_template")).toBe(FAMILIES.length);
      expect(count("SELECT COUNT(*) n FROM achl_check_code")).toBe(11);
      expect(count("SELECT COUNT(*) n FROM achl_catalog_item WHERE status='approved'")).toBe(15);
      expect(listFixtures(db, { family: "lab_legal", split: "dev", status: "approved" }).length).toBeGreaterThan(0);
      expect(listFixtures(db, { family: "lab_legal" })).toEqual(generateFixtures("lab_legal", Array.from({ length: 12 }, (_, i) => i + 1)));
    } finally {
      db.close();
    }
  });

  it("reseeding adds userChecks to an older revision in place without touching requiredChecks", () => {
    const db = openAchlDb(join(tempDir(), "achl.sqlite"));
    try {
      seedAchl(db, SEED_ROOT);
      const row = () => JSON.parse((db.prepare("SELECT body FROM achl_template WHERE id = 'workbuddy_web'").get() as { body: string }).body);
      const current = row();
      const { userChecks, ...old } = current;
      db.prepare("UPDATE achl_template SET body = ? WHERE id = 'workbuddy_web'").run(JSON.stringify({ ...old, requiredChecks: ["web.action", "legacy"] }));
      expect(row().userChecks).toBeUndefined();
      seedAchl(db, SEED_ROOT);
      expect(row().userChecks).toEqual(userChecks);
      expect(row().requiredChecks).toEqual(["web.action", "legacy"]); // immutable per revision
      expect(row().revision).toBe(current.revision);
    } finally {
      db.close();
    }
  });

  it("seed catalog fragments are plain Markdown", () => {
    for (const entry of SEED_CATALOG) {
      const path = join(SEED_ROOT, "catalog", entry.family, entry.file);
      const text = readFileSync(path, "utf8");
      expect(text.startsWith("#!"), path).toBe(false);
      expect(text.trim().length, path).toBeGreaterThan(0);
    }
  });
});

describe("Family type", () => {
  it("is the five families", () => {
    const expected: Family[] = ["jobbench_professional", "lab_legal", "workbuddy_office", "workbuddy_web", "workbuddy_code"];
    expect([...FAMILIES]).toEqual(expected);
  });
});
