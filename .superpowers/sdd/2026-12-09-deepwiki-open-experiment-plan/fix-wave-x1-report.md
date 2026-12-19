# Fix wave X1 report

Status: DONE_WITH_CONCERNS

Tests: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 637 passed (baseline 586). New file `tests/backend/understanding/test_und_fixwave_x1.py`: 32 tests.
Checks: `git diff --stat HEAD` on content.py / structure.py / prompts.py is empty; `no_html(_replacement` count in fn_pages.py = 1; `html.escape` in fn_mock.py kept (2); no CR/BOM in new files, no control chars in sources.

## Files changed
`reach.py` (schema bounds, shapes, stored-data provenance, `_ast_dead` dominance, A3 `preempted`, D-29 `failure_path`; normalised to LF), `catches.py` (B5, app-level handlers, middleware), `graph.py` (validator functions, `class_facts`), `fn_usecases.py`, `fn_rules.py`, `fn_phrase.py`, `fn_pages.py`, `fn_diagrams.py`, `fn_matrix.py`, `ui_errors.py`, the new test file.
Not touched: content.py, structure.py, prompts.py, engine_v2, writer, page_checks, validate, brief, context, model, extract, run.

## Items
| # | Item | State |
|---|------|-------|
| 1 | A1-a + A2 (Field max_length at the framework boundary, BoolOp/IfExp/Attribute shapes, loop-append, `via` proof) | done, 5 tests |
| 2 | Stored-data checks (`C<n>` table, off diagram and tests) | done, 4 tests |
| 3 | A3 "Normally pre-empted by E<n>" (`Reach.preempted`, `UCException.preempted_by`) | done, 2 tests; fires on UC-TAS-01 E23 -> E11 |
| 4 | B1a validator guards, B1b twin merge ("also checked later at ...") | done, 2+ tests |
| 5 | B2 remap of a DB error | done, 3 tests |
| 6 | B3 catalogue and step text use the remapped message | done, 3 tests |
| 7 | B4 app-level handler / framework default 500 + fallback UI text | done, 6 tests |
| 8 | B5 handler that neither raises nor reads the exception is a Swallow | done, 3 tests |
| 9 | D-29 | dominance (`_ast_dead`) + per-edge verdict done, 2 tests. Left: the failure-path action is listed only in the use case's `unreachable` list (model), not yet rendered under its exception row. |
| 10 | D-33 by-name rule needs `f.fn` on the walk | done, 1 test |

## Replay (cached extraction, stub model; `pages_x2` vs `pages_x0`): audit items
| Item | State | New page text |
|------|-------|---------------|
| 19 (GOA-03 linked ids >100 / repeats) | FIXED | E6, E9 gone from UC-GOA-03 |
| 18, 20 (or repeat a task link) | FIXED | the "unique milestone tasks" row is gone with the dead guard |
| 21, 23, 59 (validator before service guard) | LABELLED | validator rows now listed with status 0; twin merged as "also checked later at ..." where conditions match |
| 30, 34 (DB error remapped) | FIXED | UC-GOA-03 E9 "Goal not found" 404; remap shown on the guard row and check step |
| 33 (login "12 to 128 characters") | FIXED | E10 gone from UC-AUT-05, E9 gone from UC-AUT-07, E9 gone from UC-OWN-01 (D-33) |
| 39, 49 (inner message after remap) | FIXED | catalogue and step show the catcher's message |
| 41, 42 (GOA-05 bound on stored column) | LABELLED | `C1 422 Linked task lookup requires at most 100 unique IDs`, in "Consistency checks on stored data" |
| 43, 44 (GOA-04 same) | NOT | `E2 422 Linked task lookup...` still a real exception (A1-b DB CHECK is out of scope) |
| 50 (catalogue rule only on dead guards) | not exercised | no change observed on this slice |
| 60, R4 (guard pre-empted by an earlier check) | LABELLED | UC-TAS-01 E23: "... Normally pre-empted by E11." |
| 61 (unmapped exception shown as raised) | LABELLED | status 0 rows without a handler show "(framework default)" 500 |
| R3 (stored manifest task_ids) | NOT verified | no such row in x0 or x2 on this slice |
| 29 login delay (D-29) | FIXED | step 9 "recalculates delay" gone from UC-AUT-05 Main Flow; in `unreachable`: "it only runs after a failure: ... except handler at core/auth/routes.py:327" |
| UC-ACC-03 | FIXED (see concerns) | 7 -> 1 exceptions: E2-E7 removed by B5 |

## Exception rows that disappeared or moved
- UC-ACC-03 (7 -> 1): E2 and E3 "Invalid email identifier", E4 "Authentication state changed; retry", E5 "Authentication required", E6 "Reauthentication required", E7 "CSRF protection is not configured". The callback handler `except (HTTPException, IntegrityError)` does rollback + `return response` without reading the exception.
- UC-AUT-05 E10, UC-AUT-07 E9, UC-OWN-01 E9: "Password must contain 12 to 128 characters" (D-33; function not on the walk).
- UC-GOA-03 E6, E9: dead guards (A1-a). Rows moved to the consistency table: UC-AUT-01/02/03 C1, UC-GOA-05 C1, UC-TAS-04/05 C1.
- New real rows (validator guards, status 0): UC-GOA-01 (+3), GOA-03 (+8), GOA-04 (+1), GOA-05 (+1), TAS-01 (+8), TAS-02 (+2), TAS-04 (+5), TAS-05 (+5). Total exceptions 193 -> 214.

## Deviations (author's call)
- Status guards and authorization guards are never classed as stored consistency checks.
- A validator-method guard whose class is not a parameter class of the entry handler is classed as stored (response or internal types).
- Stored rows are numbered `C<n>`, so E numbers of real rows are unaffected.
- The catalogue remap pass rewrites a statement only when the quoted raised message is found in it.
- D-29 applies only to calculation, state_transition and notify.send facts, and only to handlers whose `try` body holds a raise or a followed call.
- `reach.py` was CRLF in part; normalised to LF.

## Concerns
- UC-ACC-03 lost 6 rows through B5; the controller should confirm that the google-callback handler really never surfaces the error (one handler catches HTTPException and returns a prebuilt response).
- D-29 failure actions are not yet rendered under their exception ("the system then sets a sign-in delay").
- New validator rows in GOA-01/03/04/05 and TAS-01/02/04/05 include some on response-like types (UC-GOA-05 E1, UC-GOA-04 E1) that the validator-input heuristic did not move to the stored table.
- UC-GOA-04 / 43, 44 still shows the stored-column bound as a real exception (A1-b not in this wave).
- `tests/backend/understanding/test_und_fixwave_y2.py` and `page_checks.py` were being edited by another worker during this run; not mine.
