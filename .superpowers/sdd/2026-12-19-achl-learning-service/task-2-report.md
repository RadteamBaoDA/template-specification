# Task 2 report: templates, check codes, runnable seed fixtures, seed catalog

Status: DONE. Commit `589270b` on branch `achl/t2` (worktree `.worktrees/achl-t2/sample-code`).

## Implementation
- `app/achl/templates.ts`: `FAMILIES`, `LANGUAGES`, `Family`, `Language`, `CHECK_CODES` (8 entries, exact order from brief), `Template`, `FixtureTask`, `SEED_CATALOG` (15 entries: 5 prompts + 10 skills; office skills are `workbook-enumerate@1` / `workbook-reconcile@1`).
- `app/achl/fixtures.ts`:
  - mulberry32 seeded PRNG; canonical JSON (sorted keys) + sha256 digest over `{prompt, inputs, checkTemplate, requiredChecks}`.
  - `generateVariants(family, seeds)` → `{task, reference, wrong}`. `reference` is a correct snapshot (includes source files the checks read, e.g. `source.txt`). `wrong` is one bad snapshot plus the `checkId` it must fail.
  - `generateFixtures(family, seeds)` = tasks only. Deterministic.
  - Split: `sha256(group)[0..4] % 3 === 0 → holdout`, else dev. Split depends only on group, so groups never cross.
  - `seedAchl(db, rootDir)`: loads `templates.json`, `CHECK_CODES`, 5×12 seeded fixtures (status approved, origin seed) and the 15 catalog items (status approved). Everything runs in one `tx`, with `INSERT OR IGNORE`, so re-running is idempotent. Scope `local`.
  - `listFixtures(db, {family?, split?, status?})`: reads `body` JSON, ordered by family then seed.
- `achl-seed/templates.json`: 5 templates (revision 1, language en, keywords en/vi/ja).
- `achl-seed/catalog/<family>/{prompt.md, skill-*.md}`: 15 plain Markdown files, no shebang.
- `tests/achl/fixtures.test.ts`: 10 tests.

### Schema change (the only one)
`app/achl/db.ts`: added nullable `body TEXT` to `achl_fixture`. Reason: the table had no column for the prompt, inputs, checkTemplate or requiredChecks, and `listFixtures` must return full `FixtureTask`s. Status and origin are stored inside `body`. This is an additive change in `CREATE TABLE IF NOT EXISTS` only. A DB already created by Task 1 will NOT get the column (no ALTER guard added). Fine for fresh DBs; flagged below.

## Design choices
- Group = `<family>:<structural shape>`. The shapes are real structural flags (quarter count, report-total position, page count, header line, hidden Refunds tab, summary tab order, DOM order and tag for web, patched file stem and directory for code).
- The first draft gave only 4–5 groups per family. The hash split then left `lab_legal` with 0 holdout groups and `jobbench_professional`, `workbuddy_office` and `workbuddy_code` short of holdouts. I added structural flags and widened ranges until each family met ≥2 dev and ≥2 holdout groups. The split rule itself is unchanged.
- Catalog: `profile = 'any'`, `language = 'en'`, `origin_study = NULL`, `triggers = JSON(keywords)`.
- Template `toolCeiling` values (`read_file`, `write_file`, `run_node_test`) and `permittedSources` are my own picks. Nothing in the brief fixed them.

## TDD evidence
RED (`npx vitest run tests/achl/fixtures.test.ts`, before implementation):
```
 FAIL  tests/achl/fixtures.test.ts [ tests/achl/fixtures.test.ts ]
 Error: Cannot find module '../../app/achl/fixtures.js' ...
 Test Files  1 failed (1)
      Tests  no tests
```

GREEN iterations:
- Pass 1: 6 passed, 4 failed. Two real failures: (a) the legal reference snapshot omitted `source.txt`, which `checkLegalPinpoint` needs, so I added it to `reference` and `wrong`; (b) group split coverage (see above). Two others were test-setup issues: the catalog test used placeholder file names, and `rmSync` hit EPERM because an open DB handle was not closed on failure. Fixed with `try/finally` and by iterating `SEED_CATALOG`.
- Final: `npx vitest run tests/achl/fixtures.test.ts`
```
 ✓ tests/achl/fixtures.test.ts (10 tests)
 Test Files  1 passed (1)
      Tests  10 passed (10)
```

Full suite and typecheck, run before commit:
```
> agent-sample@0.1.0 typecheck
> tsc --noEmit
(exit 0)
 Test Files  12 passed (12)
      Tests  222 passed (222)
```

Test coverage: determinism; group/split disjointness; ≥2 dev and ≥2 holdout groups per family (60 seeds); office hidden-refunds and derived-total counterexample present; reference passes and wrong fails the expected check with its code, for every family (2 seeds each, real `checks.mjs`); T10 calibration set reproduces every expected verdict and errorCode; `CHECK_CODES` exact list; `seedAchl` counts (5 templates, 8 check codes, 15 approved catalog items) idempotent on second call; `listFixtures` equality with `generateFixtures`; catalog fragments not shebang.

## Files
- Created: `app/achl/templates.ts`, `app/achl/fixtures.ts`, `achl-seed/templates.json`, `achl-seed/catalog/**` (15 files), `tests/achl/fixtures.test.ts`
- Modified: `app/achl/db.ts` (one line: `body TEXT` on `achl_fixture`)

## Self-review
- No edits outside `sample-code/`. The rust-lightweight-agent checks were read only, imported via the path in the brief.
- `.mjs` import in TS: a dynamic `import()` with a cast, so `tsc --noEmit` stays strict and passes.
- Checks are run in the test with `env: {}`, so `office.*` and `web.action` are not short-circuited as unavailable.
- Snapshots for `code.*` include every baseline file, so `code.boundary` compares real digests.
- Scratch `/tmp/gen_block.txt` removed. Nothing written to the spec repo root (a mis-cd'd write attempt wrote nothing; verified).

## Concerns
1. The `body` column is missing on any `achl_fixture` table already created by Task 1. Fresh DBs are fine. If a shared dev DB exists, it needs a migration (ALTER TABLE ADD COLUMN body) before `seedAchl` runs.
2. Split coverage depends on the hashed group labels. Any future rename of a structural shape can move groups across splits. That is inherent to the spec's rule.
3. Web `wrong` check spawns isolated node subprocesses; the test is ~1 s total, so acceptable.
4. CRLF warnings on commit (git autocrlf on this machine). Content is LF in the repo as written.

## Fix round 1

- **C-1 / I-1** (`app/achl/fixtures.ts`): `group` now derives only from agent-visible shape. Removed prof `totalFirst` (reference-only). Web: `tag`/`statusFirst` now stated in `spec.md` (visible), so they stay in group. Office: `summaryFirst` visible via Summary tab order in `source-sheets.json`. Prof gained visible variety (label style `q|Q|period-`, unit in ledger header `amount_USD|EUR|VND`) to keep ≥2 holdout groups. Hash split rule unchanged. Tests: `no digest or agent-visible shape appears in both dev and holdout (seeded set)` (checks digest, [prompt,inputs], group).
- **I-2**: office `source-sheets.json` includes derived Summary tab in `summaryFirst` order. Test `office seeds include the hidden-refunds workbook and the derived-total counterexample` now asserts on `v.task.inputs`.
- **I-3**: code `baselineFiles` hashes every input (incl. TASK.md); `reference = {...inputs, ...fix}`. Covered by `a fixture's checkTemplate passes checks.mjs on a correct answer and fails on a wrong one` (code.boundary + code.tests pass on reference).
- **M-1**: groups-per-split test runs on `SEED_FIXTURE_COUNT` seeds.
- **M-2**: `wrong` → `wrongs[]`; added code.tests (buggy code unchanged) and office.safety (`=CMD|...` row) variants. Test: `every family has a wrong variant per required check it can fail`.
- **M-3**: `.gitattributes`: `sample-code/achl-seed/** text eol=lf`.

Commands (sample-code): `npx vitest run tests/achl/fixtures.test.ts` → 12/12 pass (red first: 4 failed before generator fix); `npx vitest run` → 12 files, 224 tests pass; `npm run typecheck` → clean.

Seeded set (12 seeds) groups dev/holdout: prof 7/4, legal 5/3, office 5/3, web 3/4, code 7/2.
