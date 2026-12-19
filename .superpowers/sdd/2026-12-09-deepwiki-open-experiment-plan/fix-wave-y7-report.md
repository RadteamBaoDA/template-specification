# Fix wave Y7 report (developer wiki v2: open points of Y6 and writer hints)

Status: DONE_WITH_CONCERNS

Scope kept: `page_checks.py`, `context.py` (in `deepwiki-open/api/services/wiki/understanding/`), tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y7.py`. `writer.py`, `engine_v2.py`, `validate.py`, `brief.py` not changed. `fn_*.py`, `reach.py`, `catches.py`, `graph.py`, `parsers.py`, `ui_errors.py`, `origins.py` not touched. `labels.py` only imported (`text_for_key`), not changed. No commit, stash, checkout, reset. `.env` not read. No subagents.

## Items

### 1. Generic last segment (`page_checks._last_segment_in_cited`, `_distinctive`, `_STOP_WORDS`, `_VERBS`, `_code_text`)
- Real cause: rule 1 took any last segment that occurred in the raw cited lines, so `shell.sign.out` became `out`.
- Change: the segment must have length >= 4, not be in `_STOP_WORDS` (English stop words and common prepositions) or `_VERBS`, and occur as an identifier in the cited lines with string literals and comments removed (`_code_text`).
- Test first: 2 tests failed before (`out` used; a segment that occurs only in a string used). Now pass.

### 2. Invented dotted keys (`_key_real`, `_chain_in_code`, replaces `_all_segments_in_file`)
- Real cause: "every segment occurs in the cited file" counted scattered words.
- Change: a key is real when it occurs as written in its file (code or string literal), as a contiguous chain (`a.b.c` or `a["b"]["c"]`), or as a catalogue key (`text_for_key`). Used by `known_at` (identifier check) and `_rewrite_span`.
- Test first: scattered-words test failed before (key kept), catalogue-key test failed before (key removed). Now pass.
- Y6 test changed: `test_key_whose_every_segment_is_in_the_cited_file_is_kept_as_real` is now `..._but_not_as_a_chain_is_not_real` (`GoalStore.enabled` is rewritten to `enabled`). This is the behaviour the item asks for.

### 3. UI action label through the catalogue (`_label_phrase`)
- Real cause: rule 2 read only `label`; the slice6 facts carry `label_key`.
- Change: `label` text, else `text_for_key(label_key)`, else the humanised last segment of `label_key` (`ident_words`).
- Test first: two tests failed before (no rewrite, removal). Now pass.

### 4. Rule 6 verb test (`_drop_parenthesis`)
- Real cause: a parenthesis holding only the span was always dropped.
- Change: not dropped when the word before the parenthesis is a verb (`_VERBS`), i.e. the span is the object of that verb. The subject-at-start test was already there.
- Test first: failed before (`reads (`orphan.setting`)` became `reads`). Now passes; the noun case still drops.

### 5. Writer hints (`context._hints`, `_row(..., hints)`, `assemble` block 2)
- a. "used only by tests": callers from call edges (all methods of the class for a method); with no call edge, the snapshot files that name the function or its class (owner file skipped). Marked only when every such file is a test file.
- b. write facts (`data.effect` op create/update/delete) under an `if`: "only when <condition>", the test of the nearest enclosing `if`/`elif` line (brackets and `:`/`{` removed), cut at 80 characters.
- c. `disabled={expr}` on the fact's lines: "disabled when <expr>" with the expression as written.
- d. declared-only events: existing note kept; test added.
- Test first: the new test module failed to import (`_hints` missing) before the code; the individual assertions were then run after the code and pass.
- Not verified on real output: in this clone the test files are not in the call graph (`u.edges` has no test source) and nothing outside `modules/goals/public.py` names `GoalService` (grep of `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`). So the `GoalService` hint (arch:173) cannot fire on this repo; the audit said "no caller outside tests", so the test files it used are not in this clone.

### 6. Call-pair check on the three wrong-caller W (`check_call_pairs`)
- Replay of the audit sentences: tasks:128 (`list_tasks` ... `reads `goal_id` through `_task_goal_locator``) was missed. Real cause: the gap is longer than 60 characters and starts with "function also reads", so `_CALL_GAP` (verb first, <= 60 chars) fails. Fix: a gap whose last words are a code span followed by "through" or "via" (`_NEAR_THROUGH`) counts as the call; the object of "reads" is the span before "through".
- tasks:56 (`They validate fences before a page is returned.`) and tasks:57 (`create_task_in_uow` ... `reconciles goal links`): NOT caught. Real cause: the sentence has no second function in a code span (the pair check needs two), so it is a verb-object claim. I tried a subject-clause rule (verb after the subject span or after "and", verb names a function by its first word). Replay on slice6 gave false removals ("`_valid_csrf` checks the cookie shape ...", "`list_deadlines_within` runs a bounded query ...", "Deleting a task goes through ... `TaskActions`"), so it was removed. Nothing for tasks:56/57 is in place.
- Test first: the code change for 6 was made before its test (order deviation). The new test (`test_tasks_128_...`) passes and the Y2 call-pair tests (10) still pass.

## Test results
- `tests/backend/understanding/test_und_fixwave_y7.py`: 18 passed (items 1-5, 6 for tasks:128).
- `test_und_fixwave_y6.py`: all pass; one assertion changed (see item 2).
- `test_und_fixwave_y2.py`, `test_und_fixwave_y5.py`: pass.
- Full suite (understanding + services + routers + schemas): see the final section.

## Replay: slice6 `pre_check_pages` (rewrites)
Before = Y6 final state (`scratchpad/y7/before_clean.txt`); after = this wave (`scratchpad/y7/after_rewrites.txt`). 34 rewrites before, 40 after.

Changed lines:
- overview: `shell.sign.out` no longer rewritten to `out`; it is now a catalogue key and kept as written (`shell.sign.out` is a translation key, see concern 2). `account.change.password` likewise kept (catalogue key).
- overview: `AcceptPlanButton.onClick` -> `onClick` (was kept as real under Y6): the key is not written as a chain in its file.
- overview: `TaskActions.delete` -> the "Delete task" action in `TaskActions`; `DeleteTaskDialog.confirm` -> the "Delete task" action in `DeleteTaskDialog` (label through the catalogue, item 3).
- core-auth: `_login_precheck:lock` -> — (table cell; was kept under Y6).
- apps-web-modules-goals: `validation.title.required` -> — (table cell); `validation.milestones.max` -> a check in `GoalForm.addMilestone`; `proposal.tasks.due` -> —; `item.due_at.timezone` -> — (were kept as real under Y6; none is a chain in the code, see concern 3).
- configuration: `tasks.id` -> — (was `id`; `id` is shorter than 4 characters, so rule 1 no longer applies).

Removal replay (`scratchpad/y5/replay.py`, the 31 identifier removals of the Y5 run): 29 KEPT-REWRITTEN, 2 KEPT-OTHER (`account.change.password` and `shell.sign.out` sentences, now kept as catalogue keys), 0 STILL-REMOVED.

Call-pair removals on slice6 (`scratchpad/y7/replay_calls.py`): 0 before, 0 after. No false removal introduced.

## Concerns
1. Catalogue keys in sentences: `shell.sign.out` and `account.change.password` are real translation keys, so they stay as code spans in the page ("Signing out runs `shell.sign.out`."). Correct under the rule, poor for a reader. Owner call: rewrite catalogue keys too?
2. Length >= 4 (brief item 1) turns short descriptor fields into em dashes in table cells (`tasks.id` -> —). Owner call if short field names should keep their name.
3. The "chain or catalogue" rule (item 2) rewrites four keys the Y6 report kept as real (`validation.milestones.max`, `validation.title.required`, `proposal.tasks.due`, `item.due_at.timezone`); none is a chain in the code. Their outcome is right under the brief's rule.
4. Item 6: tasks:56 and tasks:57 are not caught (see item 6). A check for them needs verb-to-function knowledge that the replay shows gives false removals.
5. The writer hint for `GoalService` cannot be checked on this clone (see item 5).
6. Parenthesis verb test (item 4) uses a verb list, no POS. A verb outside the list keeps the old drop.
7. Concurrent edits: `page_checks.py`, `context.py` and the test files were changed on disk by someone else during this run (notices received). I re-read before each edit and kept their content; no conflict found, but re-check the final diff.
8. One test outside my files failed once (`test_und_fixwave_x3.py::test_x3_3c_...`) and passed on re-run: transient, from the other worker's files.

## Final verification
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 777 passed, 0 failed (run after all changes; one transient failure of `test_und_fixwave_x3.py` in an earlier run passed on re-run).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
- CR count 0 for `page_checks.py`, `context.py`, `test_und_fixwave_y7.py`, `test_und_fixwave_y6.py`; no BOM.
- Replay scripts and outputs: `scratchpad/y7/` (`before_clean.txt`, `after_rewrites.txt`, `replay_calls.py`, `calls_after.txt`).
- Y6 tests: one assertion changed (item 2); Y5 and Y2 tests unchanged.

## Test-first record
- Items 1, 2, 3, 4: test written first, run, failed for the stated reason, then code.
- Item 5: the test module was written first; it failed on import (`_hints` absent), then code; assertions were not seen failing individually.
- Item 6: code first, test after (order deviation; the pre-change behaviour was reasoned from the code and the Y2 tests, not run).
