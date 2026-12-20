### Task 2: Templates, check codes, runnable seed fixtures and seed catalog

**Files:**
- Create: `app/achl/templates.ts`, `app/achl/fixtures.ts`, `achl-seed/catalog/<family>/{prompt.md,skill-*.md}`, `achl-seed/templates.json`, `tests/achl/fixtures.test.ts`

**Interfaces:**
- Consumes: `openAchlDb`, `tx` (Task 1).
- Produces:
  - `type Family = "jobbench_professional" | "lab_legal" | "workbuddy_office" | "workbuddy_web" | "workbuddy_code"`.
  - `CHECK_CODES: ReadonlyArray<{checkId: string; code: string; order: number}>`, exactly in this order:
    - `prof.artifacts → PROF_MISSING_OUTPUT`
    - `prof.totals → PROF_TOTAL_MISMATCH`
    - `legal.pinpoint → LEGAL_SOURCE`
    - `office.safety → OFFICE_HOSTILE`
    - `office.coverage → OFFICE_COVERAGE`
    - `web.action → WEB_ACTION`
    - `code.boundary → CODE_REGRESSION`
    - `code.tests → CODE_REGRESSION`
  - `interface Template {id; revision: number; family: Family; language: "en"|"vi"|"ja"; requiredChecks: string[]; permittedSources: string[] /* extensions */; outputContract: string; constraints: string[]; toolCeiling: string[]; keywords: Record<"en"|"vi"|"ja", string[]>}`.
  - `interface FixtureTask {id; revision; family; codes: string[]; group: string; split: "dev"|"holdout"; status: "approved"|"draft"|"revoked"; origin: "seed"|"operator"; prompt: string; inputs: Record<string,string>; checkTemplate: unknown; requiredChecks: string[]; digest: string; seed: number}`.
  - `generateFixtures(family: Family, seeds: number[]): FixtureTask[]`. It is deterministic. Each variant's `checkTemplate` has exactly the shape `checks.mjs runPublicChecks({template})` expects for that family.
  - `seedAchl(db, rootDir: string): void`. It is idempotent and loads templates, check codes, fixtures (status `approved`, origin `seed`) and catalog items (status `approved`).
  - `listFixtures(db, {family?, split?, status?}): FixtureTask[]`.
- Seed catalog per family:
  - `<family>-base@1` (kind `prompt`), plus two skills `<family>-<workflowA>@1` and `<family>-<workflowB>@1`.
  - For office, the skills are `workbook-enumerate@1` and `workbook-reconcile@1`.
  - Fragments must be plain UTF-8 Markdown with no `#!` and no script extension.

- [ ] **Step 1: Write the failing tests**

```ts
it("generates the same fixtures for the same seeds", () => expect(generateFixtures("workbuddy_office",[1,2])).toEqual(generateFixtures("workbuddy_office",[1,2])));
it("never lets a group cross splits", () => { /* for every family, groups of dev ∩ groups of holdout = ∅ */ });
it("each family has ≥ 2 dev groups and ≥ 2 holdout groups", () => {});
it("office seeds include the hidden-refunds workbook and the derived-total counterexample", () => {});
it("a fixture's checkTemplate passes checks.mjs on a correct answer and fails on a wrong one", async () => {
  const { runPublicChecks } = await import("../../../rust-lightweight-agent/benchmarks/achl/checks.mjs");
  // for one fixture per family: write a builder-supplied correct snapshot → all pass; wrong snapshot → expected code
});
it("the T10 calibration set still passes", async () => { /* loadFixtures() + runPublicChecks reproduce every expected verdict */ });
```

- [ ] **Step 2: Run** `npx vitest run tests/achl/fixtures.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Generators vary sheet sets and amounts (office), clause page (legal), source counts (prof), button IDs (web) and the file under patch (code). All values come from a seeded mulberry32.
  - Each variant also emits a reference-correct snapshot. That snapshot is used only by tests.
  - The `group` of a variant is `<family>:<structural-shape>`. Split assignment is `hash(group) % 3 === 0 → holdout`.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): seed templates, runnable fixtures and baseline catalog`.

