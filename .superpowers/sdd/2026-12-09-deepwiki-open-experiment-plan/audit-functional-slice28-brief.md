# Brief: full accuracy audit, functional slice28 (round 15 live run after X12, vs round 14)

Read only. Never read `deepwiki-open/.env`. Change nothing. One output file:
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round15.md`. Write it page by page as you go (a cut-off must leave a usable partial file). Describe the test repository only as "a web application".

## Inputs
- Evidence dir: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/`
  - new run: `slice28-functional_pages/`, `slice28-functional_run_report.json`, `slice28-functional_citations.json`.
  - baseline: `accuracy-audit-slice-round14.md` (method, C/W/V, element types, round-14 totals and V causes) and `slice27-functional_pages/`.
- Source repo, read-only: `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` at `31d120c`.
- Wave since round 14 (read items and concerns first, same folder as this brief): `fix-wave-x12-report.md`.
- Spec: open points Q-FA-10, Q-FA-16 and rules FA-RUL-17..25 in `D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md`.

## Method
Same as round 14: full re-score of every element on every page, same element types, same C/W/V rules. Reuse round-14 evidence where an element is unchanged.

## Tasks
1. Page-by-page scores and totals by element type, vs round 14.
2. X12 live checks, each C/W/V with source evidence:
   - X12-1: rule-missing rows (BR-GEN-65 and every row built by `rule_missing`) state the rule's own full condition (BR-GEN-65: all parts, not 4); `_not_found` rows with coverage guard.
   - X12-2: goal sentences. Run report `goal_reasons` shows 9 fallbacks of 32 use cases (round 14: 22-26), generic_actor 2. Judge each fallback goal sentence and a sample of model goal sentences: no generic actor ("User", "The system" where the template named an actor), no "(title)"/"(state)" placeholder, no "Create goal Goal." doubling.
   - X12-3: no "AI-proposed" / AI claims unsupported by source (controller grep: 0 "AI-proposed").
   - Mockups: e.g. "Mark (title) (state)" checkbox label in the task list mockup (fn-feature--cap-3f0d8680.md:310) — judge whether a placeholder leak is a defect class.
3. W sweep: every new W with source evidence. Round 14 W count is the bar.
4. Remaining V grouped by cause, one line each on whether a code rule could fix it. Note NW4 (model wording) status.
5. Verdict for the functional track: W 0 (or only model wording), V not worse than round 14, X12 items fixed.

Reply only: totals line, X12 check counts (C/W/V), new W items (if any), verdict, residuals for the spec's open points.

## Run facts (controller)
186 s, 71 pages, 32 use cases. Citations: file 100 %, range valid 98.97 %, with range 95.6 %, names supported 47.1 % (slice27 47.9 %; same noisy heuristic). rule_repairs 40 (35 ok), removed_sentences 12. goal_reasons: UC-AUT-08 generic_actor, UC-AUT-05 generic_actor, UC-AUT-01/UC-OWN-02/UC-AUT-07/UC-ACC-04/UC-GOA-01 slot_check, UC-GOA-07/08 conditional_effect_entity.
This is the closing audit of the functional track.
