# Fix wave U report

Status: DONE_WITH_CONCERNS (U1-U4 done; offline stub model only).

Tests: `tests/backend/understanding` 481 passed (476 baseline - 1 removed T0 test + 3 U1 tests + U2, U3, U4 = 481);
`services routers schemas` 79 passed. `git diff --stat HEAD -- content.py structure.py prompts.py`: empty. No CR / BS bytes in edited files.

## U1 - status-only match rule
Removed: `status_count` / `status_ok` in `fn_usecases._with_ui_texts`, the `status_ok` parameter of `ui_errors.find_ui_text`,
test `test_t0_status_only_text_needs_exactly_one_guard_with_that_status` (replaced by 3 tests below).
New: `ui_errors._needles` returns `(pattern, is_status_only)`; `_condition()` (the matched line plus up to 2 lines each side while
its parentheses are open/closed) and `_foreign_code()` = rule (a); `find_ui_text(..., in_scope)` takes a callable for rule (b);
`fn_usecases._with_ui_texts` builds `in_scope(path, line)`: allowed functions = reached UI functions + direct UI callers
(`call` edges whose dst is in reach); no known function range around the line -> the file must be a screen file / ui_action file.
Code and message matches are untouched.

Two things the brief did not say:
1. In (a) a literal inside the condition that is a catalogue key (`t('a.conflict')` on the same line) is not a "code" even
   though `is_code` accepts dotted names; otherwise every one-line `if (status === 409) show(t('x.y'))` would be refused.
   (`_foreign_code` skips literals that `_keys_in` resolves.)
2. In (b) the use case's own screen component (a function named like `entry.screen`, UI file) is also allowed. Without it
   the literal rule refused UC-TAS-05 BR-TAS-43/44/46 and UC-TAS-01 BR-TAS-23: the 409 test is `TaskForm` line 265
   (`mutation.error.status === 409`), and TaskForm -> useTaskSaveMutation -> updateTask is two hops, so TaskForm is not a direct
   caller of the reached function. The test is for the very call of the use case, so I allowed the screen component. Remove
   the `allowed |= ...` line in `fn_usecases._with_ui_texts` to get the literal rule.

### Table (slice, stub model; "T0" = wave T result from its report, "no rule" = measured, all status matches accepted)
Count of exceptions with a UI text: T0 6 (wave T report; its count was 11 -> 6), no rule 11, U1 11 (status-only among them: 9; refused by (a): 0, by (b): 0, with the screen component rule).
Literal rule without the screen-component line: (b) refused 4 (UC-TAS-05 x3, UC-TAS-01 x1), (a) refused 0.

| use case / rule | status | status test (UI file:line) | text key (line) | T0 | U1 | right? |
|---|---|---|---|---|---|---|
| UC-ACC-01 BR-GEN-89 | 429 | account-deletion.tsx:162 | tooMany (162) | kept | kept | yes, delete-account call |
| UC-AUT-10 BR-GEN-89 | 429 | change-password-dialog.tsx:50 | password.tooMany (50) | kept | kept | yes |
| UC-GOA-02 BR-GOA-10 | 409 | goal-detail.tsx:304 (`remove.error.status === 409`) | goal.deleteConflict (490) "Goal revision is stale; no deletion was replayed." | kept | kept | yes by the reasoning: delete-goal endpoint, every 409 shows this text (the guard "linked task revision counter exhausted" is a 409 of that call) |
| UC-TAS-01 BR-TAS-23 | 409 | proposal-review.tsx:362 (`accept.error.status === 409`) | proposal.conflict (117) "Goal revision conflict..." | kept | kept | yes by the reasoning, NOT refused: this use case is "accept plan" and the entry is `acceptPlan` from ProposalReview; the test sits in the function of the same screen/call. The text is imprecise for "task id occupied" but it is what the client shows for that 409. Expected refusal did not happen: the source says the test belongs to this call. |
| UC-TAS-03 BR-TAS-45, BR-TAS-46 | 409 | task-detail.tsx:297 (`remove.error.status === 409`) | task.deleteConflict (180) | dropped by T0? no: kept | kept | yes (delete task call); T0 dropped them in its own list, they are back |
| UC-TAS-05 BR-TAS-43, 44, 46 | 409 | task-form.tsx:265 (`mutation.error.status === 409`) | task.conflictDraftRetained (146) | dropped | kept | yes, stale revision on the update form |
(UC-ACC-01 BR-ACC-33 and UC-AUT-10 BR-AUT-25 are code matches, unchanged.)
Note on T0 column: wave T's report lists UC-TAS-03 BR-TAS-45/46 and UC-TAS-05 BR-TAS-43/44/46 as dropped, and kept UC-ACC-01 x2, UC-AUT-10 x2, UC-GOA-02, UC-TAS-01.

Tests (`test_und_fixwave_t.py`): `test_u1_two_guards_with_one_status_both_get_the_text`, `test_u1a_code_conjunction_refuses_status_match`
(404 test also names `'stale_revision'`), `test_u1b_status_test_outside_reached_function_is_refused` (test in a function that is not reached).

## U2 - actors on feature page
`fn_pages.cap_actor_names`: capability actors, else actors of its use cases in first-seen order, no duplicates (was `sorted`; used by overview and now by
feature page). "Who Uses It" prints that list; when it comes from the use cases the last item carries a citation run (the engine test
requires evidence on every list; cap.actors bullets stay as before). Slice: 7 feature pages now have the section (tasks: 2 actors).
Test: `test_u2_who_uses_it_falls_back_to_use_case_actors_in_first_seen_order`.

## U3 - entity names in diagrams
Cause: `PageBuilder.entity_name` returns `business_name`, which the Brief fills with a description sentence ("Persistence model ..."), and
`fn_usecases._title` built titles "update task <business_name>" the same way (titles are diagram labels).
Fix: `PageBuilder.diagram_entity` (entity name, namespace stripped) passed to `feature_map`, `use_case_flow`, `data_diagram`;
`_title` uses the business name only when it is at most 4 words and does not end with "."; else the entity name.
Test: `test_u3_diagrams_name_entities_by_entity_name_not_description`. Slice: 45 Mermaid blocks, 1 still shows the sentence (see concerns).

## U4 - mock buttons
`fn_mock.build_mock`: actions are read in source order (path, start); only the first action that is a command use case trigger stays primary,
the rest are secondary; primary comes first. Test: `test_u4_one_primary_button_the_first_command_in_source_order`.
Slice goals page: 4 mocks, 3 primary buttons, no mock with two.

## Changed assertions
- `test_und_fixwave_t.py`: removed the T0 test; `_t0_world` extended (404 line with code, an unreached function, a 410 guard).
- `test_und_engine_functional.py` line 57: failure message of the evidence assert uses `p.title` instead of `p.key` (WikiPage has no `key`; it crashed instead of reporting). Assertion itself unchanged.

## Offline run
Scripts in scratchpad: `u_repro.py` (U1 table), `t_pages.py u` (pages). Pages: `experiment-evidence/umwelt-os/wave-t-samples/` refreshed
(fn-feature--tasks/goals/auth, fn-uc--UC-TAS-02/03/05, fn-overview).

## Concerns / not done
- The capability name for tasks (and the page title, overview table, overview context map node, "updates <sentence>." step text, test/rule page titles)
  is still the Brief description sentence; not an entity name, outside the diagram builders. 1 Mermaid block (overview context map, node c4) still shows it.
- UC-TAS-01 BR-TAS-23 and UC-GOA-02 BR-GOA-10 keep a text that is right only by the "same status, same text" reasoning (text names a revision conflict, guard is an id/counter problem). Source lines above.
- (a) and (b) refuse nothing in the slice with the screen-component allowance; they are covered by unit tests only.
- Not run against a real model.
