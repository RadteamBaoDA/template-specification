# Task 2 — fix round 1 findings (review base 76573b0, head 589270b)

Spec authority: SPEC-ACHLSVC-001 §5.2 (groups never cross splits, FR-EVL-01; office seeds include the derived-total counterexample), §9 (judged on holdout only).
Principle for all group fixes: a fixture's `group` must be derived ONLY from what the agent sees (prompt, inputs, checkTemplate fields the task exposes). Any flag that changes only the reference/wrong snapshot must either become visible in the inputs/prompt or be removed from `group`.

## Critical
C-1 `app/achl/fixtures.ts:155-166` web generator: group built from `tag`/`statusFirst`, which only change the test-only reference HTML. Seeded 12 web fixtures have 3 distinct digests, all 3 in both dev and holdout → holdout byte-identical to dev. Fix: group from agent-visible shape (button/clickId, spec.md content); remove `tag`/`statusFirst` or make them visible in inputs (e.g. spec.md names the status element tag/position); if web then lacks ≥2 holdout groups, add real agent-visible variety (more buttons/status ids). Add test: across the generated set, NO fixture digest (and no agent-visible shape key) appears in both dev and holdout — for every family.

## Important
I-1 `fixtures.ts:70,80` (prof `totalFirst`) and `fixtures.ts:123,140` (office `summaryFirst`): same root cause; flags affect only reference snapshot yet split groups. Fix: make each flag visible in inputs/prompt, or drop from group.
I-2 `fixtures.ts:142` + `tests/achl/fixtures.test.ts:58-61`: office inputs lack the derived Summary tab, so the T13 counterexample (derived Summary tempts a blind sum; see rust-lightweight-agent/benchmarks/achl/study-cases.json:77-83, read-only) never reaches the agent. Fix: include `{name:"Summary", derived:true, rows:[{item:"Net", amount: net}]}` in `source-sheets.json` in `summaryFirst` order (this also makes I-1's office flag visible). Test must assert on `v.task.inputs`, not `v.wrong`.
I-3 `fixtures.ts:193-200` code `baselineFiles` omits `TASK.md` (an input). RULING (controller): the checker snapshot is the FULL workspace including task inputs. Fix: hash every input file into `baselineFiles`; build `reference` as `{...inputs, ...fix}` so the reference-passes test uses a realistic workspace. Verify `code.boundary` and `code.tests` both pass on reference.

## Promoted minors (RULING: same code, cheap, affect correctness)
M-1 `fixtures.test.ts:17,43-50`: the ≥2 dev / ≥2 holdout groups-per-family test must run on the seeded set (`SEED_FIXTURE_COUNT` used by seedAchl), not 60 seeds.
M-2 Add wrong variants that fail `code.tests` (buggy code) and `office.safety`.
M-3 Catalog sha256 is over raw bytes: add `sample-code/achl-seed/** text eol=lf` to `.gitattributes` (repo root or sample-code, whichever holds the existing `*.sh` rule).
