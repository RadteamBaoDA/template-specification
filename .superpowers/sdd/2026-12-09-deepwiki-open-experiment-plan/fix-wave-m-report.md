# Fix wave M report

Status: DONE_WITH_CONCERNS (M1-M8 all implemented; see "Not verified / deviations").

Tests: `tests/backend/understanding` 370 passed (354 + 16 new in `test_und_fixwave_m.py`); `tests/backend/services routers schemas` 79 passed. Golden: no difference. No docker, no real model; the extraction cache copy `scratchpad/cache_l` (older than the live cache) was read, the live cache was not touched.

## Per item: cause and change (api/services/wiki/understanding/)
- M3 (cause as guessed): the wrapper's `except X` facts are `rule.guard` with `outcome=throw`, `quote="except TaskMissing as exc:"`, `condition_text="exc is TaskMissing"`, `exception_type="HTTPException"` (the thrown type, not the caught one). `fn_rules.py` `caught_types(f)` (quote `except X` / `catch (X e)`, condition `exc is X` / `isinstance(exc, X)`, last dotted segment). `_guard_rules` drops them (no rule, no "http exception"); `fn_usecases._build` skips them (no step, no exception). The raising fact on the walk (`exception_type == X`) is the item, worded by its own message/type. A caught type that nothing raises on the walk therefore vanishes, a raised one shows as the raising fact only (my simplification of "kept ones are worded from the raising fact").
- M1 (cause confirmed): `_validation_rules` keyed by `(entity guessed from the field name, field, constraint)`; every class with a `password` field and an unresolved entity landed in one group. `fn_rules._owner` = entity (by name/table) else the class prefix; groups are `(owner, field, constraint)`; a bare field joins only a single owned group; `Rule.entity` is still the guess. `Rule.merge_key` kept as `target:constraint` (pinned by existing test). `fn_usecases.on_walk`: a bare UI field name from a directory outside the walk's files is no longer attached by name (the account-deletion `password` max 128 was on the login use case). The "only the facts on the walk" display rule is not implemented beyond this (see below).
- M2: `fn_rules.is_collection(quote)`, `validation_text(..., collection=)`, `Rule.collection`; "<Field> may contain at most/at least/between n items". `phrase_rules` (en) and `fn_phrase._fact_text` pass it; validation rules were already never sent to the model.
- M4: `fn_usecases._conditional_write` (component of the write's file not among the components of the depth-0 handlers, or a non-throwing guard earlier in its own function), `_entity_and_side_effects` returns a third list, `UseCase.conditional_effects`, step slot `conditional`, `_compact` never merges conditional with firm steps. `fn_phrase`: `write_may` template ("The system may update Goal."), prompt text `conditional=yes`, a model sentence for such a step must contain may/if/when, title and goal fall back to templates when they name a conditional entity; goal fallback never a conditional step. `fn_pages.uc_body`: `Side effects (conditional): ...`.
- M5: `Rule.negated`, `Rule.code`, `fn_rules.is_code`; `fn_phrase._guard_statement` (frame by code, templates `guard_*` en/vi), `_phrase_batch` prompt states "rejected WHEN the following is TRUE/FALSE: <condition>", one clause expected. UC exceptions: a code is no outcome (`error_type` from the thrown type, else the code's words).
- M6: `fn_rules.rule_capabilities`: (a) capability of the use cases whose reach holds a fact's function (`fn_usecases.entry_capabilities`, uses the real use-case grouping and `_cap_code`), (b) type use, then entity (kept as last resort for rules no walk reaches: fixture needed it), (c) same component as one capability's provider handlers; L6 file-count criterion removed. `phrase_rules(..., ucs)` passes `applies_to` titles (engine_functional passes `ucs`); prompt forbids naming other operations. Inconsistency flag only for `Class.field` groups (a UI-only group is still flagged as before).
- M7: `fn_usecases.call_variants` (callers grouped by file, screen = file's `ui.screen` else outermost caller; trigger = file `ui.action` agreeing with the call's verbs, else a submit action in the walk; max 4), `_named_groups`/`build_use_cases` emit one use case per group (same entry id, own trigger/screen/title `label (Screen)`); fewer than 2 groups: unchanged.
- M8: `parsers.sniff_permissions` (router constructor, decorator `dependencies=[...]`, parameter `Depends/Security`, module-level `Alias = Annotated[..., Depends(x)]`), wired in `understand.py`. Also fixed `_FA_ROUTE_RE` so `@router.post("")` (empty path = the prefix) yields a provides fact (they were missing, so POST/GET collection routes had none). `Requires <action>.` precondition (`fn_usecases`, `fn_pages._pre_text`); `fn_matrix.build_matrix` and `brief_naming._permission_actors` ignore subject-less permissions (matrix unchanged, no `actor-`).

## Acceptance (slice tasks,goals,auth,account,en-us, stub model, cache copy)
| item | result |
|---|---|
| M1 login (UC-AUT-04) password rules | `BR-AUT-08` "at least 1" from `core/auth/schemas.py:62` (`LoginRequest.password`) only; `BR-OTH-03` (max 128, account-deletion.tsx:102) no longer attached; the 12-128 class has its own rule |
| M2 `GoalCreate.milestones` max 100 | "Milestones may contain at most 100 items" (was "...100 characters long") |
| M3 Create task | no step/exception from `routes.py:39-60`; `exc is TaskMissing/TaskConflict/ValueError` rules gone; left: 8 guards of schemas/public, all raised on the walk. Delete task (UC-TAS-03) keeps "task missing" (BR-TAS-20, BR-TAS-32 raised in `tasks/public.py`) and "task conflict" |
| M4 Create task | S8 "The system may update Goal.", summary `Side effects (conditional): Goal`, postcondition "may", goal/title do not name Goal (stub: "creates <entity>") |
| M5 stale-revision rules | code `stale_revision` rules (BR-GOA-10/17, BR-TAS-34): with the stub (no clause) statement "The condition of this rule could not be worded in business terms. (code stale_revision)"; rules with a message: `Rejected with "<message>"`; with a clause (tests): `Rejected with "m" when <clause>`, `Rejected when <clause> (code x)` |
| M6 rules per capability | before 79 GEN of 247 (wave L); now GEN 134, TAS 41, AUT 31, GOA 20, ACC 16, OWN 9, AUTH 9 of 260. Rules in `tasks/public.py` reached only by goal use cases stay GOA (4); the export / "Task link changed" rules are no longer GOA |
| M7 `PATCH /api/v1/tasks/{}` | 2 use cases: UC-TAS-04 "Mark {title} {state} (Task list)" (chooses on TaskList), UC-TAS-05 "update task ... (Task form)" (submits TaskForm); 32 use cases (was 31) |
| M8 | `auth.permission` facts (subject empty) for `tasks/routes.py` lines 66,122,140,159,180 and `goals/routes.py` 65,90,108,127,148,171 (27 in the slice); "Create task" Preconditions: `Requires workspace write.` |
| pages | 61 pages, none with `['`, `shows ""`, `.max_length`, `action handle` |

## Changed assertions (existing tests)
- `test_und_fn_phrase.py::test_rule_statements`: BR-ORD-05 `'Rejected with "Insufficient stock for this order" when The condition must hold'` (was "The condition must hold.", the guard frame is code now).
- `test_und_fn_phrase.py::test_rule_statement_guard_fallback`: failed clause keeps `Rejected with "Insufficient stock for this order"`, not `unworded` (was the fixed unworded sentence).
- `test_und_fixwave_d.py::test_d3_rule_truncated_and_near_shapes`: guard statement is "Fine one." or ends with " when Fine one".
- `test_und_fixwave_l.py::test_l6_...`: orphan rule on a walked file is `GEN` (L6 file criterion removed by M6).
No golden difference.

## Not verified / deviations
- M1: "a rule shown in a use case shows only the facts on that use case's walk" is only met through the owner split plus the by-name tightening; a rule whose facts span api+db+ui layers of one class still carries all layer values.
- M3: caught types are never kept as own items, whether or not something raises them (equivalent on pages).
- M4: a throwing guard before a write does not make it conditional (literal reading would mark the primary write `may` and remove it from the goal); only non-throw guards (return_error/redirect/message) count.
- M6: GEN grew back to 134 because the L6 criterion is gone, as the brief demands; many shared-helper rules reach several capabilities.
- M7: the first use case's trigger/screen now come from `call_variants` too; the stub titles remain odd ("Mark {title} {state}"). `negated` is never set in the cached facts, only in tests.
- Not run: real model, docker, full generation; the cache copy is older than the live cache.
