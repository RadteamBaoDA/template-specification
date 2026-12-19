# Fix wave Q2 report

Status: DONE (all of D, E1, E2, E3, F).

Tests: understanding `424 passed` (408 + 16 new in `test_und_fixwave_q2.py`); services/routers/schemas `79 passed`.
`git diff --stat HEAD -- content.py structure.py prompts.py`: empty. No CR bytes in new/edited files. No background process left.
(Mid-wave, two `test_und_fixwave_p.py` P4 tests failed in the other worker's area, `fn_usecases`; they pass in the final run.)

## Files
- new `fn_calc.py` (reads the right-hand side from the fact's source lines; `calc_parts`, `clip`, `code`).
- `fn_phrase.py`: `_calc_statement`/`_calc_label`, templates `calc_plain|calc_cond|calc_code` (en, vi), `slot_violation` (+ `slot_check` now calls it),
  `_rule_block`/`_split_batches`/`_prompt_room`, repair call in `_phrase_batch`, `_guard_lines(u, r, around=5)`.
- `rollup.py`: `pack`, `_fit`, `reduce(..., part_step=)`, `_group_levels`, `summarize_repo` in levels, `ROLLUP_PROMPT_TOKENS = 8000`.
- `llm.py`: steps `rollup.group`, `rollup.component.part` (role summarizer); `role_of` strips `.repair` repeatedly only while the name is not a step
  (so `rule.phrase.repair.repair` works); `Run.counters`.
- `engine_functional.py`: `rule_repairs`, `rule_repairs_ok` next to `templates_used` (read from `run.counters`).
- `fake.py` (not on the brief's list; additive): echo responders for `rollup.group` and `rollup.component.part`; a `rollup.component.part` call continues a
  `rollup.component` script. Needed so the fake model path keeps working. No existing assertion changed.

## D calculation statements
Cause: `phrase_rules` sent calculation rules to the model with an empty body (no condition/message slots), the answer was empty or refused and
`_rule_unworded` set the fixed sentence. Now `phrase_rules` sets the statement by code first; the model is still asked (prompt shows the code statement and the
exact fact lines), its sentence replaces the code one only if `slot_violation` is empty with numbers/quoted literals of those lines allowed. A refused or
missing sentence never gives the "could not be worded" sentence for a calculation.
Forms read: `x = e`, `x += e` (shown `x + e`), keyword `x=e,`, `key: e` (object key; also a key that is a suffix of a longer target label), `const x = e`,
`return e` when the fact has no assignment, `a if c else b`, `c ? a : b`, two assignments split by `if cond:` / `else:` inside the fact lines.
Slice `tasks,goals,auth,account,en-us`, stub model (all 13 calculation rules): before = 13 x "The condition of this rule could not be worded in business terms."; after:
- BR-TAS-54 Completed at is `datetime.now(UTC)` when `payload.status == "done"`, otherwise `None`.
- BR-TAS-59 Task completed at is `payload.completed_at` when `"completed_at" in fields and payload.completed_at is not None`, otherwise `task.completed_at or datetime.now(UTC)`.
- BR-AUT-34 Delay is calculated as `min(2 ** (failures - _LOGIN_FREE_FAILURES), _LOGIN_MAX_BACKOFF_SECONDS)`.
- BR-GOA-24 Goal progress is calculated as `round(sum(1 for item in milestones if item.get("completed") is True) * 100.0 / len(milestones), 1)`.
- BR-GOA-23 Goal progress is calculated as `_calculate_progress(goal.milestones or [])`.
- BR-TAS-60 Task revision is calculated as `task.revision + 1`; BR-TAS-56 Expected revision ... `expectedRevision ?? task.revision`;
  BR-TAS-57 Page size limit ... `Math.min(100, Math.max(1, limit))`; BR-TAS-58 Rows ...; BR-TAS-55 Day diff (double-backtick span: the expression has backticks);
  BR-ACC-43 Operation next attempt at ... `datetime.now(UTC) + timedelta(minutes=1)`; BR-GEN-80 Task id ... `_ws_id(scope, seed["id"])`.
- BR-GEN-79 Hours until due is calculated in code (see Traceability). (the value is a call argument `(due - now).total_seconds() / 3600`, no assignment.)
Labels: business label, else `<Entity> <field words>`; bare unlabeled names get their words only (`Delay`).

## E prompts under budget
Measured offline on the whole repository (33,491 facts, 86 components, 5,676 rules incl. 272 calculations; extraction from a copy of the cache, stub model; load
about 60 s, whole script about 230 s). The cache holds no real file/component summaries, so summaries are synthetic, sized like the recorded ones; the
"before" column is the meter of the last real run (`full3-functional_run_report.json`).
| step | before (max prompt tokens) | after (max, calls) |
|---|---|---|
| rule.phrase | 11,937 | 4,787 (198 calls) |
| rollup.component | 8,903 | 7,626 (86) + `rollup.component.part` 7,908 (11) |
| rollup.repo | 22,001 | 1,667 (1) + `rollup.group` 7,902 (2) |
Target used: min(B, 8,000) for roll-ups (B = 9,000 by default), min(B, 6,000) for rule.phrase.
- E1: batches cut by tokens (<= 20 rules, <= min(B, 6000)); a rule whose lines overflow gets its excerpt cut to the guard's own lines, then to 20 lines. Applies to calculation rules too (their exact lines).
- E2: `_group_levels`: deterministic `pack` of the component lines (existing order), one `rollup.group` call per group (RepoSummary shape), group records become the next level's lines; repeats until the repo prompt fits; failed group -> line built from the group's own first words; final cut of lines if still over.
- E3: `reduce(part_step="rollup.component.part")`: part calls, then the component call over the parts; an item larger than the room is cut (before, it made a prompt over the budget).
Not exactly as the brief: nothing.

## F repair
`slot_violation` returns the reason with the offending token(s) ("the number 0, 99 is not in the rule or its source lines", "the state X ...", "the role X ...",
quoted text); `slot_check` unchanged in signature/behaviour. Refused items with a model text go into one `rule.phrase.repair` call per batch (refused text +
reason + rule block with source lines; items that do not fit the limit keep their refusal). Counters `run.counters["rule_repairs"]` (items sent) and
`["rule_repairs_ok"]` (kept), in the run report. Test with a fake model answering "position is outside 0 to 99", then "position is below 100": guard ends
`Rejected with "Too big 0" when position is below 100`, counts 1/1; with an always-refused repair: 3/0 and the message-only statement as before. The
`rule.phrase refused ...` log line is kept (first pass only).

## Changed assertions / golden differences
None changed. Behaviour pinned by older tests unchanged (408 pass).

## Not verified / notes
- Real-model quality of the calculation wording and of the repair not tried (no model calls). Whole-repo prompts use synthetic summaries.
- Meter name clash: a JSON-parse repair of `rule.phrase` is also reported as `rule.phrase.repair` (existing convention); in the whole-repo stub run the 198
  `rule.phrase.repair` calls are parse repairs of the empty stub answer, not slot repairs.
- `_lines` is cached per (root, path): tests that rewrite a file need a new directory.

## Needed from the other side
Nothing.
