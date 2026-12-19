# Fix wave N report

Status: DONE_WITH_CONCERNS (one acceptance item not met: Task `free_in` is empty; cause below, outside this wave's files).

Tests: `tests/backend/understanding` 381 passed (370 + 11 new in `test_und_fixwave_n.py`); `tests/backend/services routers schemas` 79 passed; `git diff --stat HEAD -- content.py structure.py prompts.py` prints nothing. New/edited files have no CR.

## Items
- N1 `fn_rules.py` `build_state_machines`: entity facts grouped by key, one machine per (key, normalised field); states = union; initial = ORM column default, then entity-fact defaults sorted by path. Page ids in `fn_pages.py` `shells()`: `fn-lifecycle--<Entity>` or `-<field>` when the entity has several machines (title gets `(field)` then).
- N2 `parsers.py` `sniff_enums` (called in `understand.py` after `sniff_permissions`): Python Literal (multi-line), `(str, Enum)`/`StrEnum`/`Enum` string members, TS `type X = 'a' | 'b'` (multi-line), TS `enum`; needs >= 2 string values; skipped when extraction has the same key. Fact has `attrs.values` (+ `members` for classes). Lookup in `fn_rules.py`: declared type (stripped), then `<table>.<field>` (my addition: needed for the extracted `goals.status` enum, which the brief's rule 2 would not find), then `<Entity><field>`. Source order kept.
- N3: transitions whose target is not plain text (`datetime.now(UTC)`, None/null/true/false) dropped from machines; machine needs `STATUS_RE` or (enum and a transition); no states+transitions+initial = no machine. Task `deleted_at` page gone.
- N4 `parsers.py` `sniff_assigns`. Idioms covered: `var.field = rhs` (Py/TS); Python kwargs `Entity(field=rhs)` (create), `update(Entity)...values(field=rhs)` and `insert(Entity)...values(...)`; TS `{ field: rhs }` within 10 lines after `prisma.<entity>.create|update(`. Literal or `Enum.MEMBER` (via enum `members`) -> `rule.state_transition` (inferred, key `transition:<path>:<line>`, skipped when extraction has one at that line or same fn/entity/field/to); plain reference (`payload.status`) -> `state.assign` `{entity, field, function, on_create}`. Decision: a literal inside a constructor makes no fact (it is the initial value, not a change). `StateMachine` gets `free_in`, `assign_fns`, `evidence`; `label_transitions` fills `free_in` from `uc.reach`.
- N5 `fn_pages.py` `lifecycle_page`: parts exactly as the brief; empty parts not printed; fixed free sentence by code; no `###` per state; `StateMachine.states_evidence/initial_evidence` carry citation labels (fact ids are not unique across same-key entity facts).
- N6 `fn_rules.py` `state_dependent_rules` (guards and calculations; entity match by rule entity, subject variable name, or fact in a function with a `data.effect` on the entity; text has the field as a whole word or a state in quotes; cap 12, sorted by id).

## Acceptance (slice tasks,goals,auth,account,en-us; cache copy `cache_l`, stub model)
Before (7 machines) -> After (5):
- Task: 3 machines (6 states unordered/none/`datetime.now(UTC)`) -> 1: states inbox, todo, in_progress, blocked, done, cancelled; initial inbox; no `deleted_at` machine. free_in = [] (NOT MET, see concerns).
- Goal: no states -> active, completed, paused, cancelled; initial active. N6 lists BR-TAS-39 (`goal.status != "active"`, public.py:1016-1019) and BR-GOA-19 (`status cannot be cleared`, public.py:671-672).
- AccountDeletionOperation status/phase: unchanged (states sorted, no enum: type is `str`); phase still lists only `complete` with initial `queued` (pre-existing).
- Owner account_state: states active, disabled (same); gains transition `any -> disabled` (use case "accept account deletion AccountDeletionOperation") from the new sniffer at `deletion_routes.py:127`; 3 state-dependent rules listed (BR-GEN-83/86/87, all genuine `owner.account_state` conditions).
- Sniffers on the slice: 2 `data.enum` (GoalStatus in `apps/web/src/modules/goals/types.ts:6` and `modules/goals/schemas.py:12`; `TaskStatus` skipped, extraction has it), 4 `state.assign` (goals/public.py:575 create; tasks/public.py:435 create; tasks/public.py:508 `_apply_task_patch` change; tasks/seed.py:139 create), 1 inferred `rule.state_transition` (deletion_routes.py:127). No false positive seen. Rule ids after the new Owner transition shift by one in the `ACC`/`GEN` state group (BR-ACC-14 is new).

Rendered Task page (stub model; the title is the brief's entity text, unchanged by this wave):
```
## Purpose and Scope
This page lists the states of <entity name> and the changes between them. [apps/web/src/modules/tasks/types.ts:9-23]()
## States
- inbox (initial) [types.ts:4-4]() [types.ts:9-23]()
- todo / in_progress / blocked / done / cancelled  (each [types.ts:4-4]())
```
(no Changes of State, no Diagram, no Traceability: no transition and `free_in` empty.) Goal page: Purpose, States (4 bullets, `active (initial)` with `[modules/goals/models.py:43-43]()` and `[models.py:30-112]()`), Rules That Depend on the State (the two rules above); nothing else.

## Changed assertions / golden
- `test_und_fn_rules.py::test_i12_...`: the `status` field got `"default": "open"` (brief N3: a machine with no states, transitions or initial is not produced).
- `tests/fixtures/order_app.golden.json` line 62 `state_machines[0].states`: `[APPROVED, CANCELLED, PENDING]` -> `[PENDING, APPROVED, CANCELLED]` (N2c: enum source order). `final`/`no_incoming` unchanged. Stage-1 `entities` states (line 17) untouched.
- `label_transitions` reads `uc.reach` with `getattr(..., [])` because an existing test passes a stand-in use case without it.

## Concerns / not done
- Task `free_in` empty. Cause: `update_task` (`modules/tasks/public.py`) is recorded by the cached extraction with range 569-582 and calls `_admit`, `_task_goal_locator` only; the call to `_apply_task_patch` (line 630) is past the recorded end, so the call graph has no edge to it and UC-TAS-04/05 reach never contains it. This is truncated function ranges from extraction (16 of 226 Python functions on the slice end short by indentation, e.g. `process_account_deletion` 73 vs 163, `create_goal` 581 vs 592). `extract.py` is out of scope and no special case was added. Suggested wave O: after extraction, extend each function's `end` by indentation/brace and re-scan calls in the tail by plain code (will also change walks, rules and effects of many use cases, so it needs its own acceptance).
- `fix_leaks` / entity titles: Task page title shows the brief entity text (stub brief); not changed.
- Not in this wave, seen: `setattr(obj, name, value)` in goal update (`modules/goals/public.py`), order of states not inferred from guards, completion-time effects (`completed_at` guard `completed_at_only_for_done`, no function so not attached). Constructor literals (`Owner(account_state="active")`, `AccountDeletionOperation(status="queued")`) give no initial-value fact.
- Python `class X(str, Enum)` / TS enum paths are covered by unit tests only; none exist in the slice.
