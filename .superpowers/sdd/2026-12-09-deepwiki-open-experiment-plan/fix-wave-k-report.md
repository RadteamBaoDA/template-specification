# Fix wave K report

Status: DONE_WITH_CONCERNS (the first worker's session ended; finished by a second worker).

Tests: `tests/backend/understanding` 341 passed (323 + 18 new in `test_und_fixwave_k.py`); `tests/backend/services routers schemas` 79 passed.
No existing assertion changed. Golden unchanged (no difference).

## State found when this worker started
- K1 `imports.py`: done. K2 `graph.py` (`_resolve_import`, `resolve_calls(imports, paths)`, qualified-call-not-caller) and `understand.py` wiring: done.
- K3: partial. `model.type_uses`, `compute_type_uses`, `class_facts` done; walk (`fn_usecases`) and `rule_capabilities` (`fn_rules`) missing.
- K4: missing. K5: missing. K6 `sniff_writes` in `parsers.py` + call in `understand.py`: done, but missed the real case (see below).

## Changes by item
- K1 imports.py: unchanged, tests added (python/ts import forms, re-exports, `resolve_module`).
- K2 graph.py:138-176 `_resolve_call`, 57-135 `_resolve_import`/`_follow`: unchanged; tests with the failing shape (`routes.py::create_task` -> `public.create_task` via `from modules.tasks import public`, same name in both files), symbol import, unresolved package, import of a snapshot file with no target -> unknown, TS re-export, qualified call never the caller.
- K3 fn_usecases.py: `_Ctx.type_facts`, `_visit(..., taken)` emits the type's validation/guard facts first (before the function's own facts), once per use case; `rule.validation` event becomes a `check` step (`_fact_step`, `_build`). fn_rules.py: `type_capabilities`, `rule_capabilities(..., type_caps)` used only when the existing criteria give no capability.
- K4 fn_usecases.py `_build`: the fallback found was name matching: `rules_for_inputs` picked every rule whose target equals an input name ("password"), whatever class or file. Now a use case keeps a rule only if one of its facts is on its walk (walk fact, fact in a reached function, fact of a request type), or, for the by-name selection, a validation fact whose target names no owner class. `uc.rules` = rules with a fact on the walk (+ val rules). `fn_matrix._boundaries` also limited to `uc.rules` (it had the same name fallback). No "same file"/"same capability" fallback existed. The capability rules page is unchanged.
- K5 fn_pages.py: removed sentences: "No precondition found in code", "No exception found in code", "No change to data or messages found in code", "None found in code" (use-case body subsections now omitted when empty); "No change into or out of <state> is found in code" (state heading kept, no sentence); "No actor found in code" (section omitted); "No transition into these states was found in code" (removed); "No role restriction found in code" (Roles section omitted when no roles; constant kept in fn_matrix, a test pins it); coverage cell "no matching test found" -> "—"; use-case note "trigger not found in code" stays in `uc.notes` (tests pin it) but is not rendered. Coverage line `COVERAGE_LINE` added at the end of a use-case body when steps < 2 or the note "flow may be incomplete" is present; `_sentences` skips it. fn_phrase.py: no absence sentence found, nothing changed.
- K6 parsers.py `_enclosing`: extracted function ranges can stop short (create_task_in_uow cached as 390-428, the `session.add(task)` is at 443), so the line had no function. Fallback: nearest earlier function when every line between its end and the line is blank or indented deeper than its def. Fact key is `effect:<path>:<line>` (not `effect:<line>`: the fact id is `kind:key` and would collide across files).

## Acceptance (real repo, slice `tasks,goals,auth,account,en-us`, stub model, run on a copy of the cache in the scratchpad; original cache not touched)
| item | before | after |
|---|---|---|
| calls exact / inferred / ambiguous / unknown | 0 / 436 / 43 / 1298 | 122 / 335 / 22 / 1298 |
| edges routes.py -> public.py create/update/delete_task | no | yes (all three) |
| goals/routes.py handlers -> goals/public.py | no | list/create/get/update/delete_goal, accept_plan |
| `POST /api/v1/tasks` use case (UC-GOA-02, client call `createTask`) | | S2 check (16, includes `TaskCreate.*` of schemas.py and public.py guards), S4 write Task create |
| `DELETE /api/v1/tasks/{}` (UC-TAS-02) | | S3 write Task update (`soft_delete_task`) |
| Goals capability rules | | 22, 4 from `modules/goals/schemas.py` |
| login use case rules | 207+ (name matched) | 18; no fact of `core/auth/recovery.py` |
| pages containing "found in code" | | 0 of 60 (31 use cases standalone) |

## Concerns / not verified
- Guards of a class method (`ClassName.x`) are not attached by type use (only validators are), to avoid giving a service's guards to every user of the service; the brief says guards too. Author's call, easy to widen in `graph.fact_classes`.
- By-name matching remains for validation facts without an owner class (the fixture's UI form rules need it).
- Types a function uses are found by identifier scan of its lines; a type only named in a string is missed.
- Not run: real model, docker, full generation.
