# Fix wave X5 report

Status: DONE_WITH_CONCERNS

Gates (final run):
- `pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas` = **929 passed** (baseline 830; 45 new in `tests/backend/understanding/test_und_fixwave_x5.py`, the rest are wave Y8's tests that appeared meanwhile).
- `git diff --stat HEAD -- content.py structure.py prompts.py` is empty.
- `grep -c "no_html(_replacement" fn_pages.py` = 1.
- New/edited files: LF, no control characters (checked). No existing assertion was changed. Engine v2 files untouched.

## Per item

| Item | Root cause | Status | Evidence |
|---|---|---|---|
| 1 Shown binding | `_with_ui_texts` passed every UI file of the walk to `one_error_text` (X4 1b). The walk of the task-form use case includes `task-list.tsx` (both call `updateTask`), so the list's single `onError` text was bound by client function. X4 1c's `bound` also skipped the scope check for any file. | done | `ui_errors.one_error_text(trigger=)`, `find_ui_text(trigger=)`; `fn_usecases._with_ui_texts` builds `trigger` = files of the component the trigger reaches (screen file + its imports, one hop); no trigger component = no text. Tests `test_x5_1_*` (defect, X4 1b kept, X4 1c kept). |
| 2a rule merge | X4 3 `_merge_same_statement` merged guard rules by statement only; `_guard_rules` grouped by (condition, message) regardless of status, and a rule is listed once per use case (`rule.id not in guard_rules`), so a merged rule hid the second raise site. | done | `fn_rules._site_status/_site_key`; groups and merge key now include status and normalised condition (`_norm_cond`, receivers dropped). Tests `test_x5_2a_*`. |
| 2b row condition | Follows from 2a: the "only when" qualifier and the condition (CSRF `body.purpose`, throttle "remaining attempts") belonged to the first site of a merged rule. Rules now carry their own site's condition and `when`. | done (by 2a; stub replay cannot show the model's When text) | login E4/E5 (`_allow_attempt` 168-173, `_login_precheck` 200-205) are two rows with their own rule ids. |
| 2c twins | Same cause as 2a (request guard and `GoalRead` validator fused into one rule by message). | done | replay: Edit goal E12 (`goals/public.py:690-691`) and Accept E13 (`:919-920`) are back; test `test_x5_2c_*`. |
| 2d losses | Same cause. | done | replay (stub): login throttle row, login E9 "no active account" (`routes.py:392-402`), change password E3/E4/E5 (401 session missing / foreign / expired), "Session not found" as its own rules (BR-AUT-17/18, `routes.py:1264, 1275`). TS-UC-GOA-01 row for the plan bound is back with E13. |
| 3 polarity | `ui.enable_condition` is stored with kind "enabled" whatever the prop was; the mock wrote "Enabled when" for a `disabled={e}` expression. | done | `ui_errors.enable_prop` reads the prop at the fact's lines: expression equal to the fact's condition (or its leading operands) = that prop; fact holds the negation = the opposite word; no match = unknown, the extractor's word stays (this keeps "Confirm acceptance", "Cancel", "Retry" right). `fn_mock.MockAction.prop`, `mock_table`; `fn_usecases` precondition `prop` + `fn_pages._pre_text`. Tests `test_x5_3_*`. |
| 4 remap per use case | `_apply_remaps` remaps the catalogue only when every use case agrees; a use case on a catch-and-reraise path listed the raised text. | done | `fn_phrase.remap_rule_info` (called per use case in `phrase_rules`): the use case's rule statement becomes `Rejected with "<remapped>" (HTTP <status>)`; the catalogue keeps the raised text where use cases differ. Test `test_x5_4_*`. Real-model wording not visible in the stub. |
| 5 dedupe statement | The model words the clause from the source lines; X3 6 only cleaned `condition_text`. Also BR-GOA-57/46 (now BR-GOA-61/49) had no proof at all: their guard is on no use case walk, so `_drop_dead_clauses` had no votes. | done | `fn_phrase.strip_dedupe_clause` applied after the model call when `Rule.dead_clauses` is set; empty result falls back to the code-built statement. `fn_usecases._drop_dead_clauses` now judges a guard no walk reaches on every caller of its function (`Reach(u, set(), edges)`). Replay: BR-GOA-61 and BR-GOA-49 have `dead_clauses`. Tests `test_x5_5_*`. |
| 6 dead guards | No rule for an exit that already handles the same variable. | done | `reach.Reach._covered_by_earlier_exit` (called from `dead_fact`): same-name truthiness atoms (`x`, `not x`, `x is None`, `x is not None`), earlier `if c: return/raise` in the same or an enclosing block, `V = A if c else None`. UC-ACC-02: the `token is None` raise is gone, the 404 row stays. UC-AUT-01 E4 and UC-OWN-01 E7 stay (test). |
| 7 placeholders | `polish`/`esc` humanised every `{x}` including route paths; `({count})` got a second pair of parentheses. | done | `textutil.placeholders_in_words` leaves code spans and route paths alone and turns `({x})` into `(x)`; `route_paths_in_code` + `fn_pages.polish` and page titles. Replay: "`DELETE /api/v1/auth/sessions/{session_id}`", "Proposed milestones (count)". Tests `test_x5_7_*`. |
| 8 lifecycle chain | `lifecycle.scan_field` read only literals in the guarded branch itself; the code hands the next phase on from helper functions (`return await _erase_shared_stage(..)` -> `ErasureProgress("database")`). | done | `lifecycle.scan_field`: one hop into a function a guarded branch calls (only when the name is unambiguous); a `complete=True` there ends the machine in the state "complete". Replay: shared -> database -> references -> verify -> complete, plus the X3 edges. Tests `test_x5_8_*`. |

## Replay (stub pipeline, slice tasks, goals, auth, account, en-us; baseline `pages_x5_0`, final `pages_x5_3` in the scratchpad `x5/`)

| Item | Defect gone | Round-7 / earlier fix kept |
|---|---|---|
| 1 | yes: UC-GOA-08 has 0 "Task update failed" (Shown, break arm; test rows follow Shown); was 11+1+11 | yes: UC-GOA-07 still 15 cells with `task.updateFailed`, 14 on the tests page; UC-GOA-06 E9 still gets the 409 text (test; the stub page has no text file for it) |
| 2 | yes: login E4/E5 separate rows, E9 present; change password E3-E5 separate; Edit goal E12 and Accept E13 present; "Session not found" rules separate. CSRF/throttle conditions are per rule (When text itself needs a model) | yes: rules with equal message, status, condition still merge (X4 3 test), duplicates stay merged |
| 3 | yes: Load current task, Edit goal, Refresh current goal, Change password read "Disabled when ..."; Delete goal reads "Disabled when" (code span, expression cut by the extractor) | yes: Confirm acceptance, Cancel, Retry keep "Enabled when" (their stored condition is the enabling form) |
| 4 | not visible with the stub (no model wording); unit-tested | catalogue keeps the raised text (test) |
| 5 | in data: BR-GOA-61 and BR-GOA-49 carry `dead_clauses`; wording only with a real model | BR-GOA-62 (X3) unchanged |
| 6 | yes: UC-ACC-02 only has the 404 row | UC-AUT-01 E4 / UC-OWN-01 E7 stay |
| 7 | yes | X4 2b `(revision)` style kept |
| 8 | yes: the phase diagram has `shared --> database --> references --> verify --> complete` | X3 edges queued->auxiliary->remote->graph->storage->shared kept |

## Concerns

1. Files outside the brief's list that I edited: `textutil.py` (placeholders, route paths), `lifecycle.py` (item 8; X3's order-edge rule lives there), `fn_usecases.py`/`fn_phrase.py`/`fn_rules.py`/`fn_pages.py`/`fn_mock.py` (all `fn_*`). I read "the functional path" to include `textutil.py` and `lifecycle.py`; if not, those two edits (about 30 lines each) are the ones to review.
2. Item 3 is conservative: when the fact's condition matches neither the source `disabled=`/`enabled=` expression nor its negation, the word stays "Enabled when" (the extractor's kind). A wrongly extracted expression that matches nothing still reads as before. Delete goal is still a code span cut at four operands (extractor truncation; polarity is right).
3. Item 6 reads `x is None` as "x is falsy" (noted in code); an empty value is the one loose spot.
4. Item 5: rules whose guard no walk reaches are now judged on all callers in the call graph; a call the extractor did not resolve is not seen (same ceiling as the walk-based proof).
5. Item 2: rules now split by status and condition, so the catalogue grows (more rules where messages repeat) and later rule ids shift in a run; ids are per run.
6. Item 2b / 4 / 5 wording needs a real-model run to be seen in text; the stub replay shows the structure (separate rows, ids, `dead_clauses`).
7. `_merge_validator_twins` (use-case level) was not changed: the E12/E14 loss was the rule-level fusion, confirmed by the replay.
