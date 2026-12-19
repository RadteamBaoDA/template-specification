# Fix wave X4 report

Status: DONE_WITH_CONCERNS

Tests: `pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas` = 830 passed (baseline 793; 37 new in `tests/backend/understanding/test_und_fixwave_x4.py`).
`git diff --stat HEAD -- content.py structure.py prompts.py` is empty. `grep -c "no_html(_replacement" fn_pages.py` = 1. Edited files have no CR or control characters. Engine v2 developer files were not touched.

## Per item

| Item | Status | Evidence |
|---|---|---|
| 1a checkbox disabled | done | `parsers.sniff_controls`: when no `name=`/`id=` hit gives `disabled_when` (a control in a `.map` item has none), the `disabled={..}` of the fact's own line range is read. Replay: `Mark (title) (state) \| checkbox \| Disabled when admin viewer is set or toggle mutation is in progress`. |
| 1b one text for all errors | done | `ui_errors.one_error_text`: `X.error && (...)` block, `catch {..}` of a `try` that makes the call, `onError` of the mutation that makes it; the call must be one of the use case's walk, no status/code test in the block, exactly one distinct key. Wired in `fn_usecases._with_ui_texts` for rows with no other text. Replay UC-GOA-07: every row shows "Task update failed. Refresh the task ..." (`task.updateFailed`). |
| 1c update-goal 409 Shown | done | Cause: the status test (`mutation.error.status === 409`) is in `GoalForm`; the mutation is a local hook (`useGoalSaveMutation`) the extractor does not list as a function, so `GoalForm` has no call edge and `in_scope` refused the line, although X2 rule E had bound the error to `updateGoal`. `find_ui_text` now skips `in_scope` when the error source is bound to the use case's call. Replay UC-GOA-06 E9: "This goal changed elsewhere. Your draft is retained; ..." (`goal.conflictDraftRetained`). General (not name based). |
| 2a enabled/disabled words | done | `textutil.condition_words` (`!x`, `!!x`, `x`, `a \|\| b`, `a && b`, `x.isPending`, `!ready` -> "not ready", `!(..)`, `not x`; any other operand -> None -> code span); used by `fn_mock.mock_table` ("Disabled when ...", "Enabled when ..."). A flag whose words contain "disabled" stays code (it would read the wrong way). |
| 2b placeholders | done | One style `{task.revision}` -> `(revision)`, `{expected_revision}` -> `(expected revision)`: `textutil.placeholders_in_words`; applied to running text of every functional page (`fn_pages.polish`, skips code, citations, links, fences, mock), to page titles, and to mock labels (`fn_mock.esc`). Mermaid labels already drop braces (`clean`). |
| 2c raw names | done / partial | Field Limits use the written field name (`expected_revision` -> "expected revision"; the flattened `expectedrevision` came from the rule target); CamelCase / lowerCamel constant as validation statement -> words ("Due instant offset required"); error code in the "check ... rule:" step -> words ("stale revision"). Not changed: "key", "position", "next" (they are the real names of those fields), "Userinfo sub". |
| 2d constant is no entity | done | `data.effect` facts whose entity is UPPER_SNAKE are dropped in `_walk_events`; `fn_diagrams.entity_items` filters too. Replay UC-GOO-01: side effects "GoogleIdentity and Owner". |
| 2e combined entity labels | done | A merged step's entity list is one node/participant per entity (`entity_items` in `uc_effects` and `use_case_flow`); text lists use "A and B" (side effects lines, write step sentence). |
| 2f check sentence | done | `check_verify` is "The system checks {subjects}." with subjects humanised, de-duplicated within the step, joined with "and"; "verifies that x exists" unchanged. Replay: "The system checks cookie and submitted.", "checks transaction, purpose, binding and settings". |
| 2g redirect | done | "any of the {n} checks of this step fails" (VI template too). |
| 2h ".;" | done | `polish` and the test expected cell (`fn_matrix`) drop the full stop before ";". |
| 2i truncated labels | done | `textutil.cut_label`; `fn_diagrams.clean` cuts at a word boundary; `MAX_LABEL` 40 -> 60. Replay: "Action refresh current goal" in full. |
| 3 duplicates | done | Field Limits unique by (field, limit); data diagram has one node per entity; `fn_rules._merge_same_statement` merges rules of one class/source with same normalised statement, target and constraint before ids are assigned (so no id needs redirecting; replay catalogue table rows 218 -> 188 incl. the traceability table). |
| 4 empty cells | done | UC table Goal cell: first sentence cut at a word boundary, or the use case title; the column shows when any use case has a goal. Tests page: an exception scenario without a known expected result and without a status is not written; with only a status it reads "The request is rejected (HTTP n)". |
| 5 template goal | done | `phrase_use_case`: when the goal falls back to a write sentence and the use case has a UI trigger label: "<Actor> <label in lower case> (<entity>)"; else unchanged. |

## Changed existing assertions (each pins behaviour the brief changes)

- `test_und_fixwave_t.py::test_t1_mock_controls_required_and_buttons`: button cell `` `!dirty` `` -> `Enabled when not dirty` (2a).
- `test_und_fixwave_t.py` (label clean): `len(clean("x"*100)) == 40` -> `60` (2i).
- `test_und_fixwave_x2.py::test_x6_h2_...`: `Disabled when `isAdmin || m.isPending`` -> `Disabled when admin is set or m is in progress` (2a).
- `test_und_fixwave_x2.py::test_x13_...`: "the step fails (2 checks)" -> "any of the 2 checks of this step fails" (2g).
- `test_und_fixwave_x2.py::test_x7_a_reject_on_none_...`: "The system verifies task." -> "The system checks task." (2f).
- `test_und_fixwave_s.py::test_s5_...`: "The system verifies task revision, goal id." -> "The system checks task revision and goal id." (2f).
- `test_und_fn_phrase.py::test_i7_...`: "Order, OrderItem" -> "Order and OrderItem" (2e).

## Offline replay (slice tasks, goals, auth, account, en-us; stub model; baseline `pages_x4_0`, final `pages_x4_4`; scripts in the scratchpad `x4/`)

| Audit line | Result | New text |
|---|---|---|
| Loss: checkbox disabled | FIXED | see 1a |
| Loss: mark task Shown empty | FIXED | see 1b |
| Loss: update-goal 409 Shown empty (R1) | FIXED | see 1c |
| New V: UC-GOA-01/03 "The system creates Goal." | FIXED in code, not visible with the stub (the stub model answers empty; the fallback goal is used only when the use case has a UI trigger label, tested) | `User create goal (Goal)` style |
| New V: Goal cells empty on UC table | FIXED in code, not visible with the stub (no goals in the stub run); tested | title or cut first sentence |
| 37 UC-TAS-06 step 1 "Review current task or fetch tasks" | NOT | step wording unchanged (not in the X4 brief list) |
| Step 5 placeholders `{title}`, `{state}`, `{revision}`, `{expected_revision}`, `{task.revision}` | FIXED | "Mark (title) (state)", "Expected revision (expected revision) but task is at (revision)" |
| `stale_revision state`, `expectedrevision`, `DueInstantOffsetRequired` | FIXED | "stale revision", "expected revision", "Due instant offset required" |
| `key`, `position`, `next`, "Userinfo sub" | NOT | real field names, left as words |
| `SESSION_COOKIE` as entity (UC-GOO-01) | FIXED | gone from side effects, diagram, step |
| "AuthSession , Owner" | FIXED | one node each |
| Field Limits Task title twice; Task entity node twice | FIXED | one row / one node |
| rule duplicates BR-GOA-06/13/18/28-30, BR-AUT-03/06 | PARTLY | rules with the same statement, target and constraint are merged (15 fewer in the goal/task catalogue); `limit` min/max remain two rules (different constraints, pinned by L4 tests) |
| Empty cells on the tests pages | FIXED in code (no empty cell in the stub replay either way) | rows without a known result are not written |
| ".;" tests:11, 20, 21 | FIXED | "...replayed; no data changed" |
| "verifies cookie, submitted." / "verifies userinfo" | FIXED | "checks cookie and submitted." / "checks userinfo" |
| "the step fails (6 checks)" | FIXED | "any of the 6 checks of this step fails" |
| "Action refresh current go…" | FIXED | full label |
| Enabled/Disabled raw cells (`!!dueAt`, `deletion.isPending`, `refreshing`, `!ready \|\| change.isPending`) | FIXED | "due at is set", "deletion is in progress", "refreshing is set", "not ready or change is in progress" |

## Concerns

1. 1c, 1b: written test-first for 1a and 1b; 1c was fixed while diagnosing with the replay and its test added after (it fails on the old code path by construction).
2. `find_ui_text` now trusts the X2 error-source binding over `in_scope`; a status test in a component outside the walk is accepted when its error resolves to a call of the walk (guarded by the tests in the file).
3. Rule merging (3) is by statement; two layers' rules (min and max) with the same "between X and Y" statement are not merged (different constraint).
4. 1a fallback reads the first `disabled={..}` in the fact's line range; a fact spanning several controls could take a neighbour's expression.
5. `polish()` runs on every functional page build and rewrites `{name}` in running text; text that intentionally shows a template placeholder in prose is now parenthesised.
6. The goal sentence for UI use cases reads "User create goal (Goal)" (label as given, lower-cased, per the brief).
7. Item 37 and "key / position / next / Userinfo sub" left as is.
