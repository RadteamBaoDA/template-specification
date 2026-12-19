# Fix wave X3 report

Status: DONE_WITH_CONCERNS

Tests: `pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas` = 793 passed (baseline 746; 28 new in `tests/backend/understanding/test_und_fixwave_x3.py`, +19 others from the same run set).
`git diff --stat HEAD -- content.py structure.py prompts.py` is empty. `grep -c "no_html(_replacement" fn_pages.py` = 1. New files are LF (checked with Python bytes count).

## Changes by item (all general rules, no analysed-repo names in code)

| Item | Change | Files |
|---|---|---|
| 1 fresh identity | `fresh.py`: an id from `uuid*/ulid/nanoid/token_*/ObjectId` (or a column `default=` generator), carried through constructors, returns and params, is never equal to or in stored data (entity of its constructor differs from the loaded one). A flag set only in dead branches, or from stored-vs-stored tests, is dead; a write or guard gated only by such tests is dropped (`Reach.fresh_gated` at the end of `dead_fact`). | `fresh.py`, `reach.py` |
| 2 "(shown as ...)" | The note and its templates are gone from `_apply_remaps` (statement keeps the raised text where UCs differ; the client text stays in each UC's Shown column). One X1 assertion changed: `test_b3_catalogue_is_unchanged_where_the_use_cases_disagree` now asserts `"shown as" not in rule.statement`. | `fn_phrase.py`, `test_und_fixwave_x1.py` |
| 3a twin merge | `_merge_validator_twins` returns the removed twin rule ids, which leave the UC Business Rules list; a `@field_validator("f")` parameter is renamed to the field before the conditions are compared. | `fn_usecases.py` |
| 3b catch and re-raise | Cause: `session.add(..)` hid the parameter's class, so a `hasattr` else-branch was not proven dead. `_binds(rebinds=False)`; `_param_class` and `_has_attr` use `rebinds=True`. | `reach.py` |
| 3c unmapped exception | A route reached from a screen is a boundary (`reach.route_fns`); app handlers are read also from repo files outside the slice (`_WIRING` scan); a `try/finally` around `call_next` no longer counts as a catch. Unmapped class = 500 with the app catch-all message. | `catches.py`, `fn_usecases.py` |
| 4 provenance | `provenance.py`: a stored JSON key or attribute whose every write site (repo-wide, tests skipped) is bounded by N is bounded by N; tuple-unpack of a call's return tuple, `enumerate`, helper rows, filtered picks. | `provenance.py`, `reach.py` |
| 5 origin first | A model class built inside a route from its own parameters (directly or through a local) is a request type (`_request_built`), so its validators are E rows with the break arm, not C. | `provenance.py`, `fn_usecases.py` |
| 6 dedupe clause | `_dead_clauses`: an `or` operand that tests a collection for repeats (`set(..)`) and is proven false is dropped from the rule's `condition_text` when every walk of every fact of the rule proves it (`_drop_dead_clauses`). Rest of the condition stays. | `provenance.py`, `fn_usecases.py`, `fn_rules.py` |
| 7 envelope | `Catches.validation_message()` reads the app handler's literal `message`; `UCException.envelope`; Result is `422: "<envelope>" (detail: "<validator text>")` (`PageBuilder.validator_result`). Only when the handler does not echo the error text. | `catches.py`, `fn_usecases.py`, `fn_pages.py` |
| 8a/8b states and order | `lifecycle.py` (`scan_field`): without an enumeration, states = literals assigned, compared (`==`, `!=`, `in`) or passed in a call inside a branch that tests the field (only if the literal is a state elsewhere). The field is `<receiver named like the entity>.<field>`, a local assigned from it, or a parameter that a caller fills with it (one hop). Edge a -> b from a branch guarded by `field == "a"` that assigns or passes "b". Edges have no rule id (`rule: ""`, a `cite` label); no edge found keeps the old sentence. | `lifecycle.py`, `fn_rules.py`, `fn_pages.py` |
| 8c non-literal field | `_transition_rules` skips a state transition whose `to` is a call expression when the field has no literal transition. | `fn_rules.py` |

## Replay (slice tasks, goals, auth, account, en-us; stub model; baseline `pages_x3_0`, final `pages_x3_6`)

| Item | Result | New text (pages_x3_6) |
|---|---|---|
| 5, 7, 10, N1, N2 (UC-GOA-03) | FIXED | Conditional Goal side effect, step 10, postcondition, E7 and TS-UC-GOA-03-08 are gone; Features edge `R/U` became `R`. |
| 23, N3, N4 (accept) | FIXED | Accept UC lists BR-GOA-85 only; BR-GOA-78 and BR-GOA-64 are not listed. UC-GOA-01 E1 reads "(also checked later at modules/tasks/schemas.py:30-31)"; C2 merged. |
| 30 (login E6) | FIXED | `503: Sign-in is temporarily busy; retry shortly` (core/auth/routes.py:377). |
| 34 (BR-GEN-48) | NOT (partial) | UC row and test row are remapped; the catalogue statement of BR-GEN-48 keeps the raised text "Authentication state changed; retry the request" because the use cases that walk it do not all answer the same (X1 B3 rule, unchanged), and the login E6 row still links BR-GEN-48. |
| 36, 38 (UC-GOA-10 filters) | FIXED | E1 `422: Invalid task filters` (modules/tasks/schemas.py:166-167); sequence has the `break rejected` arm; no longer under "Consistency checks on stored data". |
| 50 (BR-GOA-67 "or repeat") | FIXED in data, not visible with the stub | The stub model words the rule from the message; the real model gets `condition_text` without the `len(set(..))` clause. Not confirmed on a real-model run. |
| 61 (UC-GOA-01 server-generated id) | FIXED | Row is `500: The request could not be completed` (core/errors.py:358); BR-GOA-41 reads `Rejected with "The request could not be completed" (HTTP 500)`. |
| R3, N5 (manifest > 100) | FIXED | UC-GOA-01 E9 is gone (guard dead: stored manifest of at most 100 tasks). |
| N6-N10 | FIXED | No "(shown as" text anywhere in the pages. |
| L2 (deletion phase) | FIXED | States: complete, queued (initial), auxiliary, remote, graph, storage, shared, database, references, verify; edges queued->auxiliary->remote->graph->storage->shared (database, references, verify have no edge; the code reaches them with other means). |
| BR-GOA-100 | FIXED | "can change from any state to datetime.now(UTC)" is gone; later goal rule ids shift by one (BR-GOA-101.. become 100..). |

## Exception rows that disappeared or moved (UC pages, baseline vs final)

- Gone: UC-GOA-03 E7 (item 1); UC-GOA-01 C2 (twin merged into E1); UC-GOA-01 E9 manifest (R3); UC-AUT-04 E6 reworded as the 503 row (item 30).
- Reworded to 500 "The request could not be completed" (item 3c): UC-ACC-02 E2, UC-AUT-01 E9, UC-OWN-01 E7 (before: "invariant violated: ..." and "A real password hash is required").
- UC-GOA-01 E20 became E19-style 500 row (item 61); E10..E19 renumbered one up.
- Moved out of C into E: UC-GOA-10 C1 -> E1 (items 36, 38); E1, E2 shift to E2, E3.
- Result text changed to the envelope form (item 7) on every validator row of UC-GOA-01/02/03/06/07/08.

## Concerns

1. Item 34 only partly fixed at catalogue level (see table).
2. The `rebinds` change affects `_param_class` and `_has_attr` globally (a mutating call on a parameter no longer hides its class); full suite passes.
3. `Catches.trees()` now parses repo files outside the slice that match `exception_handler|FastAPI(|Starlette(|call_next`.
4. Item 1 drops guards and effects on a proof that rests on name tracing of generated ids; unproven carries keep the text (tests cover the keep case).
5. The lifecycle scan names the receiver by the entity's last words (`operation` for `AccountDeletionOperation`); a differently named receiver is not seen. Only machines without an enumeration are scanned.
6. Removing BR-GOA-100 shifts later rule ids of that capability in a run (ids are per run; cross-reference pages were all regenerated in the replay).
7. Item 50 and item 7 wording can only be seen with a real model (stub replay shows the message form).
8. No transient failures from the other worker were seen in the last runs.
