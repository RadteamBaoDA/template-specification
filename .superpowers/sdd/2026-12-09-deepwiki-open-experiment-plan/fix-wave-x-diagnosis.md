# Fix wave X: diagnosis (read-only)

Package: `deepwiki-open/api/services/wiki/understanding/` (abbrev. `und/`). Analysed repo: `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` (abbrev. `repo/`; backend paths such as `goals/public.py` are under `repo/modules/` or `repo/core/`, web paths under `repo/apps/web/src/modules/`).
Audit: `experiment-evidence/umwelt-os/accuracy-audit-slice-round6-recheck.md`. Pages: `slice15-functional_pages/`.
Written group by group (A1 first). Read only: no code edited, no git state changed, no `.env` read.

## A1. Lookup bound "at most 100 unique IDs" (items 19, 41-44, R3)

### (1) Code shape

Guards (`repo/modules/tasks/public.py`):
```python
916  if len(task_ids) > 100 or len(set(task_ids)) != len(task_ids):        # linked_task_completion
917      raise ValueError("Linked task lookup requires at most 100 unique IDs")
869  if len(task_ids) > 100:                                               # accepted_task_results
870      raise ValueError("Accepted task manifest exceeds 100 entries")
```
Three different sources feed `task_ids`:

| Item | Use case | Caller and argument | Where the bound really comes from |
|---|---|---|---|
| 19 | UC-GOA-03 update goal | `goals/public.py:612-614,624-626` `linked_ids = list(dict.fromkeys(UUID(..) for item in next_milestones if ..))`, `next_milestones = [.. for item in (payload.milestones or [])]` | request schema `GoalUpdate.milestones: list[..] \| None = Field(default=None, max_length=100)` (`goals/schemas.py:74`); `payload: GoalUpdate` is a FastAPI body param of `goals/routes.py::update_goal` |
| 41, 42 | UC-GOA-05 get goal | `goals/public.py:739` `task_ids = _milestone_task_ids(goal.milestones or [])` -> `_task_rows_for_goal` -> `linked_task_completion` | persisted column: `CheckConstraint("jsonb_array_length(milestones) <= 100")` (`goals/models.py:58`); `_milestone_task_ids` appends at most one id per milestone (`goals/public.py:305-314`) |
| 43, 44 | UC-GOA-04 list goals | `goals/public.py:774-781`, same as above | same |
| R3 | UC-TAS-01 accept plan | `goals/public.py:873-875` `[UUID(item) for item in previous.get("task_ids", [])]`, `previous` is one stored manifest of `goal.accepted_proposals` | written by an EARLIER request at `goals/public.py:1097` from `task_ids` (one per `proposal.tasks`, `PlanProposal.tasks` max_length 100, `goals/schemas.py:174`). No DB CHECK bounds the inner `task_ids` arrays (only the manifest count, `models.py:66`). |

### (2) Where the proof fails (`und/reach.py`)

- `Reach.shape_of` has no case for `ast.Attribute` (`payload.milestones`, `goal.milestones`) nor for `ast.BoolOp` (`x or []`). Both return None, so `next_milestones` -> ListComp -> `base=None` -> max_len None.
- `Reach._name_shape` (line 341-357) drops `ids` in `_milestone_task_ids` to "not a plain assignment" because of `ids.append(..)` (`_MUTATORS`), so `return list(dict.fromkeys(ids))` is `Shape(None, True)`: unique, no bound.
- `Reach.bind_shape` returns None for a function whose walk has no incoming `call` edge (route handler reached by a `link` edge from TS, or by the framework): `_join([]) -> None`. So the schema annotation on the route parameter is never read.
- Result in all four use cases: `len(task_ids) > 100` is UNKNOWN (`_range_cmp`: `rng.hi is None`), the `or` is UNKNOWN, guard kept.
- R3: the value is read back from the database; no single-walk data flow connects it to the request that wrote it.

### (3) Smallest general rule

Rule A1-a (request schema bound), sound under "the framework validated the body":
- `shape_of(Attribute(Name p, f), fid)`:
  - if `p` is a parameter of `fid` and `fid` has no incoming `call` edge on the walk (framework or link boundary), read `p`'s annotation; if it names exactly one class `C` (strip `| None`, `Optional[..]`, `Annotated[X, ..]`) defined in the repo, that class derives from a validating base (`BaseModel` or a class that does, transitively in the repo), and `C` declares field `f` with `Field(.., max_length=N)` / `conlist(.., max_length=N)` / `Annotated[list[..], Field(max_length=N)]` (`max_items=` for pydantic v1), return `Shape(N, False)`;
  - if `p` is a parameter and `fid` has incoming call edges, return the join over callers of `shape_of(Attribute(arg_expr, f), caller)` (same pass-through as `bind_shape`, attribute carried along);
  - otherwise None.
- `shape_of(BoolOp(Or, [a, b, ..]))` = `_join(shape(a), shape(b), ..)` (the value is one of the operands); `And` likewise.
- Loop-append bound in `_name_shape`: a local `x = []` (or `[]` annotated) whose only other bindings are `x.append(e)` calls, each inside exactly one `for t in X:` loop body of `fid` (not nested in a second loop, not in a `while`) has `Shape(shape(X).max_len, False)` when that bound is known; otherwise unchanged (None). Two appends in the same loop body: bound `2 * max_len`.
With A1-a alone, item 19 dies: `linked_ids = Shape(100, True)`, both disjuncts False, guard goes to `unreachable` with proof `goals/routes.py:<line> payload: GoalUpdate.milestones max_length 100`.

Rule A1-b (persisted column bound) for 41-44 needs, on top of the loop-append rule, the type of `goal` (`session.scalar(select(Goal)...)`, `_lock_goal(..) -> Goal` return annotation) and the DB CHECK `jsonb_array_length(<col>) <= N` or `array_length` on the model class. Sound (a CHECK holds for every stored row), but it needs: return-annotation lookup for locals bound to calls, and parsing `CheckConstraint` texts of the model class. Sound but large.

R3: no sound single-walk rule. The bound holds only as a cross-request invariant ("every writer of manifest key `task_ids` writes at most 100"). Honest fallback: provenance marking. If every argument chain of the tested parameter ends at a value read from storage (an attribute of a row loaded with `session.get/scalar/scalars/execute` or a `.get(..)` on such a value) and never at a request parameter, render the row as "Internal consistency check on stored data" (no status, no "Shown to the user", no test scenario) instead of a user-triggerable exception. This is a provenance fact, not a reachability claim. The same marking is the cheap fallback for 41-44 if A1-b is not built.

### (4) What it could wrongly remove

- A1-a: a service also called with a hand-built model (`C.model_construct(..)`, `model_copy(update=..)`) skips validation. Guard: give up (None) when any walk caller builds `C` via `model_construct`/`construct`/`model_copy`. A non-validating `@dataclass` or `TypedDict` annotation must not count (base-class test above).
- Loop-append: an append inside a nested comprehension/loop or a `while`; covered by the "exactly one enclosing `for`" condition.
- Provenance fallback (R3): would also relabel a guard on stored data a user CAN overflow (e.g. a count that grows per request with no write-time bound). It only relabels, never drops, so the cost is a wrong label, not a lost fact. Keep it to guards whose message is not a validation of a request field.

### (5) Size

- A1-a: `reach.py` `shape_of` (+Attribute, +BoolOp, ~40 lines), new `_schema_bound(fid, param, field)` (~40 lines, `ast` over the class file; class index by name from `u.functions` paths or the snapshot), `_name_shape` loop-append (~20 lines). Proof text through the existing `self.proof`.
- A1-b: + `_local_type` (return annotation / `select(X)` first arg) and a model CHECK parser (~80 lines). Large.
- R3 fallback: `fn_usecases._walk_events` + a provenance helper in `reach.py` (~50 lines), `fn_pages` row variant.

## A2. "or repeat a task link" (items 18, 20, 50)

### (1) Code shape

```python
# goals/public.py:612-614  (_resolve_milestone_update)
linked_ids = list(
    dict.fromkeys(UUID(str(item["task_id"])) for item in next_milestones if item.get("task_id"))
)
# tasks/public.py:942-943  (validate_linked_tasks, only caller is line 616 above)
if len(task_ids) > 100 or len(set(task_ids)) != len(task_ids):
    raise ValueError("A goal may link at most 100 unique milestone tasks")
```

### (2) Why the wave-W dedupe proof did not apply

The dedupe proof DID apply to the second disjunct: `dict.fromkeys` -> `Shape(None, True)` -> `_len_range` gives two `_LenRange` with `unique=True` -> `_range_cmp(NotEq)` = False. But `Reach.truth` (`reach.py:432-437`) evaluates `A or B` as UNKNOWN when `A` (`len(task_ids) > 100`) is UNKNOWN (no size bound, see A1). The verdict is all-or-nothing per guard (`dead_fact`), so the guard stays, and the row text is the rule's global phrasing (`fn_phrase.phrase_rules`, LLM from the guard excerpt), which describes both halves. Item 50 (rules page BR-GOA-18) is global: the catalogue is built from `ctx.rules` with no per-walk reachability at all.

### (3) Smallest general rule

- Items 18, 20: fixed by A1-a (size half false too, guard dead, `on_walk` already skips dropped facts so BR-GOA-18 leaves UC-GOA-03).
- Without A1-a, the general partial rule: for a guard whose condition is a top-level `or`, compute the residual = the disjuncts not proven False. If the residual is non-empty and shorter, keep the row but phrase it from the residual condition text (template "Rejected with "<message>" when <residual>" or the LLM with the residual excerpt), and put the dropped disjunct plus its proof in `unreachable`. Condition: only top-level `or` of a `reject` form (for `hold`/`assert`, the dual is a top-level `and`).
- Item 50 (catalogue): a guard rule whose every fact is in `unreachable` of every use case that walks its function is "not reachable from any entry": drop it from the catalogue or move it to a "Checks no entry can trigger" list with the proof. Residual rewriting in the catalogue only when every walk proves the same disjunct false (intersection over walks).

### (4) What it could wrongly remove

- Residual: none beyond A1 (a disjunct is removed only with a proof). Risk is a phrasing that now misses context the message still carries ("unique" in the message while the When says only "more than 100"); the message is quoted verbatim, so the reader still sees it.
- Catalogue rule: a guard whose function is also reached from an entry the slice did not build (rules page covers more than the use cases). Condition: only when every function holding the fact is on at least one built walk and no unbuilt entry reaches it; otherwise keep.

### (5) Size

Residual: `reach.py` new `residual(fid, cond) -> (kept_text, dropped_texts)` (~25 lines); `fn_usecases._build` passes the residual to `UCException.condition`/`when`; `fn_phrase` template for guards with a residual (~20 lines). Catalogue flag: `fn_rules`/`fn_pages` rules page (~30 lines, needs the use-case list, which the engine already has after `_build`).

## A3. Guard dominated by an earlier check of the same fact (items 60, R4)

### (1) Code shape

```python
# goals/public.py:1048, 1065  (accept_plan)
goal = await _lock_goal(session, goal_id, scope=scope, ...)   # SELECT .. WHERE id, workspace_id FOR UPDATE (397-399)
_require_plan_acceptable(goal, proposal, manifest)
# goals/public.py:1016-1019
if goal.status != "active":
    raise GoalConflict("goal_inactive", "Plan proposals can only be accepted by an active goal", goal.revision)
# goals/public.py:967-973  -> TaskCreate(goal_id=goal.id, ...) -> create_task_in_uow -> _validate_references(payload.goal_id)
# goals/public.py:413-421  (require_active_goal_link)
goal = await session.scalar(select(Goal.id).where(Goal.id == goal_id, Goal.workspace_id == scope.workspace_id,
                                                  Goal.status == "active"))
if goal is None:
    raise ValueError("goal_id must identify an active goal owned by this account")
```

### (2) Where it is produced

`fn_usecases._walk_events` -> `reach.dead_fact` sees `goal is None`; `goal` is a local bound to a DB query, `bind` returns UNKNOWN, so the guard stays. Nothing in the package models "the row with this id was already loaded, locked and tested on the same predicate".

### (3) Rule

No sound static rule at a reasonable size. A proof needs all of: (a) value identity across three calls (`goal.id` -> `TaskCreate(goal_id=..)` -> `payload.goal_id` -> `goal_id`), (b) the query predicates of both loads (`id`, `workspace_id` equal; `status == "active"` vs. the earlier `status != "active"` raise), (c) the row lock (`with_for_update`) in the same transaction so the status cannot change in between. (a) alone is the A1-a pass-through with attributes; (b)+(c) is a query-predicate model the package does not have.

Honest fallback (sound as a label, not a drop): when an earlier guard on the same walk raises on `<row>.<f> != <literal>` (or `not in {..}`), and a later guard raises on `<x> is None` right after a `select(...)` whose `.where(..)` contains `<Model>.<f> == <same literal>`, mark the later row "normally pre-empted by E<n>" and leave it out of the test scenarios. Matching is on field name and literal only; it does not drop the row.

### (4) What the fallback could hide

A later query on a different row of the same model (another id) with the same status literal; the mark would then wrongly say "pre-empted". Narrow it: require that the later query also has `<Model>.id == <param>` and that the param binds (A1-a style pass-through) to `<row>.id` of the earlier guard's row; without that binding, no mark.

### (5) Size

Fallback: ~60 lines in `fn_usecases` (a pass over `exceptions` with the guard excerpts from `guards.excerpt`) plus the `.id` binding through `reach.bind`-like pass-through (~30 lines). Full proof: large, not recommended.

## B1. Schema validator runs before the service guard with the same condition (items 21, 23, 59)

### (1) Code shape

```python
# goals/schemas.py:185-195  request body of POST /goals/{id}/accept-plan (PlanProposal), runs before the handler
@field_validator("tasks")
@classmethod
def task_instants_are_aware(cls, value: list[TaskProposal]) -> list[TaskProposal]:
    for task in value:
        ...
        if task.due_at is not None and task.due_date is not None:
            raise ValueError("proposal due_date and due_at are mutually exclusive")
# goals/public.py:964-974  later, in the service, per proposal task
payload = TaskProposal.model_validate(task.model_dump())
... TaskCreate(..., due_date=payload.due_date, due_at=payload.due_at, goal_id=goal.id, ...)
# tasks/schemas.py:34-38  TaskCreate validator, never true here
@model_validator(mode="after")
def due_fields_are_exclusive(self) -> "TaskCreate":
    if self.due_date is not None and self.due_at is not None:
        raise ValueError("due_date and due_at are mutually exclusive")
```

### (2) Where it goes wrong (two separate faults)

| Fault | Place | Why |
|---|---|---|
| a. The outer (real) row is missing | `und/graph.py::fact_classes` | The 194-195 guard was found by `parsers.sniff_guards` (fact `rule.guard:guard:modules/goals/schemas.py:194`, rule BR-GEN-96). Its key has no `Class.` head, and `fact_classes` adds the method's class only for `rule.validation` (comment: "a guard inside a service method is not a property of the type"). So it is not in `class_facts[(goals/schemas.py, PlanProposal)]`, not in `ctx.type_facts` of `routes.accept_plan`, never on the walk. The LLM-extracted tz guard of the same validator (E1) has key `PlanProposal.task_instants_are_aware:due_at` and is attached. |
| b. The inner row is kept | `und/fn_usecases._walk_events` / `reach.dead_fact` | `TaskCreate` facts join through `type_facts` of `_create_plan_tasks_and_milestones` (K3). `dead_fact` evaluates `self.due_date is not None and self.due_at is not None` with `bind` (literal values only) -> UNKNOWN. Nothing relates it to the request validator. |

### (3) Rules

- a (sound, cheap): in `fact_classes`, a `rule.guard` whose `fn` is a method `Class.m` that carries a validator decorator (`@field_validator`, `@model_validator`, `@validator`, `@root_validator`; read from the function's first lines, as `guards.py` reads lines) belongs to `Class`. A validator is a property of the type by construction, so the service-method exclusion does not apply.
- b (sound only with data flow; large): an inner validator guard G2 of a type C2 constructed on the walk is dead when (i) the entry request type C1 (or the item type of one of its list fields) has a validator guard G1, (ii) G1 and G2 have the same condition after normalising the receiver (`self.`, the loop variable of `for v in value`) and sorting `and`/`or` operands, and (iii) at every constructor call `C2(..)` on the walk, each field named in the condition is passed as `f=<x>.f` where `<x>` is proven to hold the same values as an item that passed G1 (`for task in proposal.tasks` -> `TaskProposal.model_validate(task.model_dump())` -> `payload.f`). (iii) is the hard part: it needs value identity through `model_dump`/`model_validate` and loop items.
- b, honest cheap fallback: (i)+(ii) plus "every constructor call passes the condition's fields by the same attribute name" -> do not drop; merge G2 into G1's row (G1's message is what the user gets, since G1 runs first) and keep G2's evidence as "also checked later at tasks/schemas.py:37-38". When G1 is absent from the walk (fault a unfixed), do nothing.

### (4) What it could wrongly remove

- a: none; it only adds a fact to its own class (may ADD rows for guards in validators of other request types: they are real).
- b fallback merges a row whose inner check could fire for a different value (field changed between the two checks). The same-name pass-through condition keeps that rare; the merge keeps both evidences, so no fact is lost.

### (5) Size

a: `graph.py::fact_classes` + decorator test (~15 lines; needs access to the source lines, `compute_type_uses` already has `snap`). b fallback: ~50 lines in `fn_usecases` (normalised condition compare + constructor keyword check from the call line). b full: large.

## B2. Route remaps a database error to another status/message (items 30, 34)

### (1) Code shape

```python
# core/auth/routes.py:433-440  the guard (inside _lock_owner's `except DBAPIError`, 470-472)
if getattr(cause, "sqlstate", None) == "55P03":
    raise HTTPException(status_code=409, detail="Authentication state changed; retry the request") from exc
# core/auth/routes.py:352-358  path 1 (no catcher)
if body.identifier is None:
    account_id = 1
    if hasattr(session, "scalar"):
        unlocked_hash = await session.scalar(select(Owner.password_hash).where(Owner.id == 1))
    else:
        preview = await _lock_owner(session, 1)          # test-double branch: a real AsyncSession has `scalar`
# core/auth/routes.py:375-385  path 2 (the real one)
try:
    owner = await _lock_owner(session, account_id, wait_seconds=OWNER_LOCK_WAIT_SECONDS)
except (HTTPException, DomainError) as exc:
    if exc.status_code != 409:
        raise
    raise HTTPException(status_code=503, detail="Sign-in is temporarily busy; retry shortly", headers={"Retry-After": "1"}) from None
```

### (2) Why the wave-W catcher did not apply

`catches.Catches.verdict` -> `_end_states` follows every non-dead call edge into `_lock_owner`. Path 2 is understood (`_status_cond` decides `409 != 409` False, falls to the 503 raise; the outer `login` handler `if exc.status_code == 401` is False then bare `raise` = pass) and gives `Remap(503, "Sign-in is temporarily busy; retry shortly")`. Path 1 (`_login_verify:357`) has no `try`, so its state reaches the entry unchanged; `verdict` returns None on `any(not s.changed)`. The edge at 357 is not dead because `Reach._val` (`reach.py:413-428`) has no case for `hasattr(..)` with two arguments: `hasattr(session, "scalar")` is UNKNOWN, `_branch_false` gives no verdict, `dead_edge` is "".

### (3) Smallest general rule

`hasattr(p, "m")` is True when (i) `p` is a parameter (or pass-through of one, via `bind`-style caller join) whose annotation names a class `T`, and (ii) either `T` is defined in the repo and declares `m` (method, attribute, or field, own or inherited through repo bases), or some function on the same walk calls `<q>.m(` / reads `<q>.m` on a parameter `q` annotated with the same `T` in a statement that is not under any `if`/`try` header that mentions `hasattr`/`getattr`/`isinstance` (the program relies on `T.m` on its main path). `_lock_owner` (`routes.py:464`) calls `session.scalar(` unconditionally on `session: AsyncSession`, so `T=AsyncSession` has `scalar`; the `else` at 356 is then dead, path 1 drops out, and the existing `Remap` applies (row: 503 "Sign-in is temporarily busy; retry shortly"). `not hasattr(..)` follows from `truth`.

### (4) What it could wrongly remove

A branch written for objects that really lack `m` at runtime although annotated `T` (duck typing, a `Protocol`/`Union` annotation). Exclude: annotations that are `Union`/`|` of several classes, `Any`, `object`, `Protocol` classes; and require the unconditional use to be on the walk (not just anywhere in the repo). The dropped branch is the test-double path; for the use case it is correct to drop.

### (5) Size

`reach.py`: `_val` case for `hasattr` (~10 lines) + `_has_attr(T, m)` over the walk's parsed functions (annotation of params from `_FnAst.node.args`, scan `ast.Attribute` reads; ~35 lines). No change in `catches.py`.

## B3. Catalogue and step text keep the inner message after a remap (items 39, 49; BR-TAS-48)

### (1) Code shape

```python
# tasks/schemas.py:166-167  TaskFilter validator (inner message)
    raise ValueError("instant filters must include a timezone offset")
# tasks/routes.py:85-107  the only constructor on the list-tasks walk
    task_filter = TaskFilter(view=view, ..., cursor=cursor)
except ValidationError as exc:
    raise HTTPException(status_code=422,
        detail={"code": "invalid_task_request", "message": "Invalid task filters", "details": {}}) from exc
```
UC-TAS-06 E1 is already right ("422: Invalid task filters"). Two other statements are not: the main-flow step 2 of UC-TAS-06 ("checks that the request does not break this rule: instant filters must include a timezone offset", `fn-feature--cap-81273fd8.md:96`, item 39) and the catalogue row BR-TAS-48 (`fn-rules--cap-81273fd8.md:60`, item 49).

### (2) Where it is produced

- The `Remap` lives only in `fn_usecases._build` (`remapped` dict, used for `UCException.outcome/status`). The step built for the same fact (`Step(type="check", ...)`, `fn_usecases.py:782-787` and the `rule.validation` branch 788-795) keeps `facts=[ev.id]`, and `fn_phrase._step_slots` -> `_plain_text(u, fid)` (`fn_phrase.py:486-489`) prints the fact's own `message`.
- `fn_phrase._guard_statement` / `_guard_neutral` (`fn_phrase.py:879-896`) put `r.message` (the raised text) in the catalogue statement. `phrase_rules(run, rules, u, lang, ucs)` already receives the use cases (`engine_functional.py:68`) but does not look at their remaps.

### (3) Smallest general rule

- Step: when a check step's fact is in `remapped` of the use case, the step slot `rule` takes the remapped message (`rm.message or` own), same as the exception row. One line where the step is built (pass `rm` into `slots`), one in `_step_slots` (prefer `slots["shown"]`).
- Catalogue: for a guard rule `r`, collect every exception row (over all built use cases) whose `rule` names `r.id`. If there is at least one such row, every one of them has `caught_by` non-empty and the same `(status, outcome)`, and `r` appears in no use case without that remap, then `r.user_message = outcome`, `r.user_status = status`; `_guard_statement` writes `Rejected with "<user_message>" (HTTP <status>) when <clause>` and moves the raised text to the Traceability row (`raised as "<r.message>"`). Mixed or no rows: keep today's text and add `(shown as "<outcome>" on UC-x)` per distinct remap.

### (4) What it could wrongly remove

A rule also reached from an entry outside the built use cases (CLI, worker, another route) where the inner message does reach a caller. The "every row agrees" test cannot see unbuilt entries; the Traceability row keeps the raised text, so nothing is lost, only the headline changes. Restrict to rules whose facts' functions are reached only from built walks (same condition as A2 catalogue flag).

### (5) Size

`fn_usecases._build` (pass remap into the step, ~3 lines), `fn_phrase._step_slots` (~3 lines), `fn_phrase.phrase_rules` agreement pass (~25 lines), `Rule` gets two optional fields, `fn_pages.rules_page` Traceability cell (~3 lines). Small.

## B4. An exception no handler maps becomes a 500; the UI shows a generic text (item 61)

### (1) Code shape

```python
# tasks/public.py:265, 424-426   class TaskConflict(Exception) ... raise TaskConflict("task_id_conflict", "Server-generated accepted task ID is already occupied")
# goals/routes.py:38-58  _call maps only GoalMissing (404), GoalConflict (409), ValueError (422); TaskConflict is none of them
# core/errors.py:357-372  app-level fallback
@app.exception_handler(Exception)
async def internal_error(request: Request, exc: Exception) -> JSONResponse:
    return JSONResponse(status_code=500, content={"error": {"code": "INTERNAL_ERROR",
                        "message": "The request could not be completed", "details": {}, "requestId": request_id_value}})
```
```tsx
// apps/web/src/modules/goals/proposal-review.tsx:362, 117
const conflict = accept.error instanceof ApiError && accept.error.status === 409;
<p>{conflict ? t('proposal.conflict') : t(ownerFailureKey(error, 'goal.ownerMissing', 'proposal.acceptFailed'))}</p>
// shared/owner-failure.ts:13-14: 404 -> missingKey, 401/403 -> 'ownerAccessDenied', else fallbackKey
```
User gets 500 and sees `proposal.acceptFailed` = "Could not accept this proposal. Review the current goal and try again."

### (2) Where it goes wrong

UC-TAS-01 E17: `status 0`, `caught_by []`, outcome = the guard's own message; the tests page turns it into the expectation (item 61). `catches.Catches._end_states` returns the unchanged state when it reaches a function with no incoming call edge (`routes.accept_plan`, reached by a `link` from TS); `verdict` then returns None (`any(not s.changed)`). App-level handlers (`@app.exception_handler(T)`) are never read; `type_statuses` (`ui_errors.py:47`) reads only `except` mappings next to an `HTTPException(`.

### (3) Smallest general rule

At the framework boundary (state unchanged, `fid` has no incoming call edge, the route file is a FastAPI/Starlette router), resolve the app-level handler:
- Collect `@<x>.exception_handler(T)` decorators and `<x>.add_exception_handler(T, h)` calls in the repo `.py` files (one parse of decorated functions).
- Order the exception's ancestry as Python does (MRO: the type, then its bases left to right, depth-first from `Catches.bases()` kept as lists, then `Exception`, `BaseException`). Pick the first `T` that has a handler.
- If that handler's body is `return JSONResponse(status_code=<int literal>, content=<dict>)` -> `Remap(status, message)` where the message is `content["message"]` or `content[<k>]["message"]` (extend `_text` to one nested dict). A handler that passes `exc.status_code`/`exc.detail` on (`render_http_error(..)`) keeps the state as it is (today's behaviour). Any other body: no verdict.
- No handler found and the app is FastAPI/Starlette: `Remap(500, "Internal Server Error")` (framework default; mark it "framework default" in the evidence).
- Every app that includes the router must give the same result (one app here); else no verdict.
UI text for a status with no status test in the bound handler (see E): take the final fallback of the error-text expression, i.e. the `else`/`:` branch of the status test that the error object hits for that status. That needs the E binding plus evaluating the small helper (`ownerFailureKey`: `404`, `401/403` tests, else the third argument). Cheap version: when the status is 500 and the bound handler shows exactly one text through a `cond ? t(a) : t(<helper>(err, b, c))` whose helper's tests do not include 500, use the last literal key argument `c`; anything else leaves "Shown to the user" empty (no guess).

### (4) What it could wrongly remove

- A middleware that catches before the app handler (custom `BaseHTTPMiddleware` with `try/except`): the rule would give the handler's 500 while the middleware answers otherwise. Condition: no `try`/`except` around `call_next(` in any middleware class of the repo, else no verdict.
- The UI fallback rule could pick the wrong key if the helper has more branches than read; limited to helpers whose every branch is a status test returning a literal or a parameter.

### (5) Size

`catches.py`: handler index (~40 lines), MRO ordering (~15), boundary lookup in `_end_states`/`verdict` (~15), `_text` nested dict (~3). UI fallback: ~40 lines in `ui_errors.py` (one-hop helper read). Medium.

## B5. Google callback still lists "Invalid email identifier" (UC-ACC-03, outside the sample)

### (1) Code shape

```python
# core/auth/routes.py:1069-1075  (google_callback; `response` is the redirect built earlier and returned on every failure)
    userinfo = token.get("userinfo")
    if not _google_userinfo_valid(userinfo):
        return response
    try:
        email = normalize_account_email(userinfo["email"])
    except ValueError:
        return response
# core/auth/public.py:83-87  (get_active_account, the only other caller on this walk)
        try:
            if normalize_account_email(owner.email) != owner.email:
                return None
        except ValueError:
            return None
```
`response = Response(status_code=303, headers={"location": "/login?google=error"})` (`routes.py:1048`). The guards are `core/auth/public.py:29-34` and `36-37` (`raise ValueError("Invalid email identifier")`); UC-ACC-03 E2/E3 (BR-GEN-63, BR-GEN-77) have `status 0`, `caught_by []`.

### (2) Why it is kept

`catches.Catches._run` (`catches.py:259-267`): a handler that ends in `return <v>` is "swallow" only when `_drops(v)` (`return`, `None`, `False`, `0`, `""`, empty literal). `return response` (a Name) is classed "unknown" ("builds a response, redirects ... a result of its own"), so `verdict` returns None for the callback path and the guard stays, although the `get_active_account` path is a proper swallow.

### (3) Smallest general rule

A handler is "does not pass the error on" (Swallow for the purpose of the exception table) when it (i) contains no `raise` on any statement path, and (ii) never reads the exception variable (`except T as e` with no `e` use, or no `as`). Then the guard's message cannot reach the caller, whatever the handler returns. Keep today's "unknown" when the handler reads `e` (it may put `str(e)` into the response). The Swallow reason names what is returned (`returns response at routes.py:1075`), so the page can still say "an invalid e-mail ends the sign-in with the callback's redirect" if wanted (optional alternative-flow row built from the `return` expression; not needed to fix the W).

### (4) What it could wrongly remove

A handler that returns an error response built WITHOUT the exception (e.g. `return JSONResponse(status_code=400, content={"message": "Bad e-mail"})`): the guard row disappears but a different user-visible error exists. Keep that case as today: if the returned expression is a call to `JSONResponse`/`Response`/`HTTPException`-like with a status >= 400, or a name bound in the handler to such a call, use the existing `http` branch (Remap) instead of Swallow. Only a returned value that is not an error response (a name bound before the `try`, a redirect, `None`) counts as Swallow.

### (5) Size

`catches.py::_run`: ~15 lines (exception-variable use test with `ast.walk(h)`, plus the "returned value is an error response" exclusion). No other module.

## C. Effects the create path never runs (items 5, 7, 10)

### (1) Code shape

```python
# tasks/public.py:427-428, 459-474  (create_task -> create_task_in_uow; no idempotency key on this path)
    else:
        task_id = uuid7()                       # fresh identity
    goals = await _locked_goal_ids(session, [payload.goal_id], ...)    # [] when goal_id is None (377)
    result = await create_task_in_uow(session, payload, ...)
    if goals:
        await goal_public.reconcile_task_milestone(session, result.id, goals, ...)
# goals/public.py:508-537  (reconcile_task_milestone)
        changed = False
        milestones = deepcopy(goal.milestones or [])
        ...
        for milestone in milestones:
            if milestone.get("task_id") == str(task_id):       # never true for a fresh uuid7
                ...  changed = True
        progress = goal.progress if goal.manual_progress else _calculate_progress(milestones)
        changed = changed or goal.progress != progress          # true only if the stored progress is stale
        if not changed:
            continue
        ...
        goal.milestones = milestones; goal.progress = progress; goal.revision += 1   # 535-537
```

### (2) Gate, and what the create path passes

The Goal write runs only when `changed`: (a) a milestone of the goal links `task_id` and its completion flips, or (b) the stored `goal.progress` differs from the recomputed one (non-manual goals). On the create path `task_id` is `result.id` = a fresh `uuid7()` (`tasks/public.py:428`), so (a) is false in practice; (b) is a stored-data condition (only after an inconsistent earlier write). So "may update the Goal" is literally possible (repair of stale progress) but "to record the new task and its progress" (S10 and the postcondition, `fn-uc--UC-TAS-02.md:63, 79`) is false: nothing records the task.

Where produced: `fn_usecases._conditional_write` marks the write conditional (guard `if not changed: continue` before it), the step is `{"entity": "Goal", "op": "update", "conditional": True}`; the sentence comes from the LLM phrase pass (`fn_phrase.phrase_use_case`), template `write_may` = "The system may {op_verb} {entity}.". The purpose clause "to record the new task and its progress" is model text that `slot_check` lets through (it only checks entity/state/role tokens).

### (3) Rule

- Removal: no sound single-walk rule. (a) needs a "fresh identity" rule (a value from `uuid1/4/7()`, `ULID()`, etc., carried through `Task(id=..)` -> `_to_task_read(..)` -> `.id` into the comparison cannot equal a stored value: attribute flow through a constructor and a return, large); (b) is a cross-request invariant on `goal.progress`. Even with (a) the write stays reachable through (b), so the effect must not be removed.
- Wording (sound, cheap): a conditional write step is rendered by template only, never by the model: "The system may update <entity> (<fields>) when <gate>". `<fields>` = the attributes the write fact's lines assign (`goal.milestones`, `goal.progress`, `goal.revision`, already read by `parsers.sniff_writes` `_SET_ATTR`); `<gate>` = the condition of the dominating `if not X: continue/return` or `if X:` header in words of the assigned names only (`milestones or progress changed`), or omitted when not a plain name. Same for the postcondition line. No purpose clause.
- Side effects (conditional): Goal (item 5) is then accurate as a conditional effect; the audit's "never" holds only under the stored-data invariant. Suggest the page says "(only when stored milestone state or progress is out of date)" via the gate, rather than dropping it.

### (4) What it could wrongly remove

Nothing is removed. The template loses the model's paraphrase for conditional writes (less fluent). If the gate is not a plain name/negation, the gate clause is omitted (no guess).

### (5) Size

`fn_phrase.phrase_use_case`: lock `write` steps with `conditional` to the template (~5 lines, `_locked` already exists for some items); `_step_slots` adds `fields` (~10 lines, from the effect fact's lines); gate text in `fn_usecases` (~25 lines, header above the write within its function, using `branches._condition`). Small.

## D. Old text (items 1, 29, 33, 37)

| Item | Code shape | Where produced | Smallest general rule | Could wrongly remove | Size |
|---|---|---|---|---|---|
| 1 Delete task Note "status set from request" | `tasks/public.py:829-831` `# deleted_at hides it from live views` / `task.deleted_at = datetime.now(UTC)`; delete takes no status. The fact is `rule.state_transition:delete_task:deleted_at`, step `{"entity": "Task", "from": [], "to": "datetime.now(UTC)"}`. | `fn_diagrams.py:180-187`: a transition whose `to` is code-like prints `w["status_set"]` = "status set from request" (`fn_diagrams.py:26`), with no check of field or source. | (a) A `rule.state_transition` whose `to` is not a literal member of the entity field's enum/check-constraint states is not a state transition: emit a `write` step "sets <field words>" (field from the fact's `attrs.field` or the assigned attribute on the line), and no lifecycle edge. (b) Keep "from request" only when the `to` expression's root name is a parameter of the fact's function that binds (A1-a pass-through) to an entry request parameter; otherwise "<field words> set". | None; a real `status = payload.status` keeps the request wording through (b). | `fn_usecases._build` transition branch (~10 lines), `fn_diagrams` note (~5 lines). Small. |
| 29 Login step 9 "calculates the delay applied to login attempts" | `core/auth/routes.py:217-227`: `if success: await redis.delete(..); return` then `failures = ..; if failures >= _LOGIN_FREE_FAILURES: delay = min(2 ** (..), ..)`. Callers: `routes.py:327` `success=False` inside `except (HTTPException, DomainError)` with `if exc.status_code == 401`; `routes.py:330` `success=True` on the main path. | `fn_usecases._build` `rule.calculation` branch (809-812) emits a main-flow step for every calculation fact on the walk. `reach.py` cannot drop it: `bind(success)` is UNKNOWN (two callers, True and False), and the module docstring says early returns give no verdict. | Two parts, both sound: (i) early-return dominance in `_branch_false`: a statement after a sibling `if c:` block whose last statement is `return`/`raise`/`continue` is enclosed by `not c` (same as an `else`). (ii) per-edge verdict: when the fact's function has several live incoming edges, evaluate the fact per edge with the parameter bound to that edge's argument; the fact is a main-flow step only if it is live for some edge that is NOT inside an `except` handler body (nor `finally`) of its caller (walk upward over callers the same way). Live only through handler edges -> it is part of the failure path: list it under the exception it belongs to (here E8/E9 "Email or password is incorrect": "the system then sets a sign-in delay"), not in Main Flow. | A fact whose `except` edge is the normal path (code that uses exceptions for control flow, e.g. `except StopIteration`). Restrict (ii) to handlers whose `try` body contains a guard/raise of the walk. | `reach.py` `_branch_false` (~20), new `live_edges(fact)` (~30); `fn_usecases._build` step placement (~20). Medium. |
| 33 Login E10 "Password must contain 12 to 128 characters" | Login schema `core/auth/schemas.py:62` `password: str = Field(min_length=1, max_length=128)`. The 12-128 rule is `core/auth/recovery.py:30-31` (`if not 12 <= len(password) <= 128: raise ValueError(..)`) and `core/auth/public.py:369-370` (create account); neither function is on the login walk (UC-AUT-05 `reach`). | Not a schema: rule BR-GEN-20 (`target "password"`, no owner class, `enforced_at ["domain"]`, facts in recovery.py/public.py) is attached by `fn_usecases._build` 847-857 (`vals = rules_for_inputs(..)` + `on_walk(r, True)`): `on_walk` by-name branch (665-667) accepts a bare-target validation fact whenever `layer != "ui"`; the M1 directory test applies to UI facts only. The walk's own `LoginRequest.password` rule (min 1) is a different rule (BR-AUT-07, step 2), so both appear. | A by-name validation fact that has a function (`f.fn` set) is attached only when `f.fn` is on the walk (`reach`). Bare-name matching stays for facts without a function (form schemas, field declarations). Also: when the walk's request type declares the same field name, no by-name rule of another owner is used. | A domain check in a function the walk calls through an edge the call graph missed (dynamic dispatch). The fact then drops from this use case but stays in the catalogue. | `fn_usecases._build.on_walk` (~4 lines). Small. |
| 37 UC-TAS-06 step 1 `chooses "['Review current task', 'fetch tasks']"` | Two call entries (`GET /api/v1/tasks`, `GET /api/v1/tasks/{id}`) merged into one `actor_action` step; `slots.label = ['Review current task', 'fetch tasks']`, `slots.mode = ['chooses', 'starts']`. | `fn_phrase._step_slots` (`fn_phrase.py:504-507`) does `str(sl.get("label") or "")`, printing the Python list repr (the `_compact` merge makes lists). | Use `_txt(sl.get("label"), sep=" or ")` and `_txt(sl.get("mode"))` (first mode) as the other slots already do. Better: do not merge actor steps of different entries in `_compact` (each entry is its own trigger). | None. | 2 lines in `fn_phrase._step_slots`. Trivial. |

## E. UI text from the wrong component action (R1, R2)

### (1) Code shape (`apps/web/src/modules/goals/`)

```tsx
// goal-detail.tsx:288-289, 304   (hook useGoalWriteMutations, 273-316: holds BOTH mutations)
const remove = useMutation({ mutationFn: (intent) => deleteGoal(intent.id, intent.revision, csrfToken), ... });
const conflict = remove.error instanceof ApiError && remove.error.status === 409;
// goal-detail.tsx:305-307, 314   same hook, the update-goal mutation
const milestoneMutation = useMutation({ mutationFn: (..) => updateGoal(id, { milestones, expected_revision: revision }, csrfToken), ... });
const milestoneConflict = milestoneMutation.error instanceof ApiError && milestoneMutation.error.status === 409;
// goal-detail.tsx:490   <p>{conflict ? t('goal.deleteConflict') : ...}</p>
// goal-form.tsx:371, 116  (the "Edit goal" form)
const conflict = mutation.error instanceof ApiError && mutation.error.status === 409;   // mutation = useGoalSaveMutation(..), calls updateGoal at 277
<p>{conflict ? t('goal.conflictDraftRetained') : saveError}</p>
```

### (2) Where it goes wrong

`fn_usecases._with_ui_texts` (920-955) -> `ui_errors.find_ui_text(.., statuses=[409])`. `ui_files` returns files sorted, so `goal-detail.tsx` is searched before `goal-form.tsx`. Line 304 matches `status === 409`. Scope rule (b) (`in_scope`, `fn_usecases.py:936-943`) asks only whether the ENCLOSING function is a walk UI function or a direct UI caller of one: `useGoalWriteMutations` calls `updateGoal` (line 307), so it is "allowed", although the tested object `remove` wraps `deleteGoal`. `_follow` then follows `const conflict` to line 490 -> `goal.deleteConflict`. The first hit wins.

### (3) Smallest general rule

Bind the tested error to its action: for a status-only match, take the root identifier of the tested expression (`remove` in `remove.error.status`, `err` in `err.status`, `error` prop). Resolve it in the enclosing function/file:
- `const X = useMutation({ mutationFn: .. })` / `useQuery({ queryFn: .. })` / any `const X = useY(..)` whose definition (same file or one import hop, as `ui_files` already does) calls client functions: the set of client functions called in that definition;
- `catch (e)`: the client functions called in the matching `try` body;
- a prop (`error` parameter of a component): the client functions bound where the component is rendered with `error={X.error}` (one hop, as `_follow` already does for props).
Accept the match only if that set contains a client function of this walk (`ui_fns`); reject if it is non-empty and disjoint; when it cannot be resolved, keep today's behaviour. Then, when two accepted matches in different components give different texts, prefer the one whose component contains the use case's trigger/screen (`uc.screen`, the trigger action's file); if still ambiguous, show both texts with their sources ("edit form: ... / milestone list: ...") rather than one.
Here: 304 rejected (`remove` -> `deleteGoal`); 314 accepted (milestone list, text `milestone.updateFailed`); goal-form 371 accepted (`mutation` -> `useGoalSaveMutation` -> `updateGoal`, text `goal.conflictDraftRetained`). The trigger "Edit goal" opens the form, so the form text is chosen; without that preference both are listed. R2 (the break arm) uses the same `ui_text`, so it follows.

### (4) What it could wrongly remove

A shared error panel fed by a hook that wraps several client calls (one mutation calling both update and delete): the set contains a walk function, so it is accepted (no loss). Loss only if the resolution picks the wrong definition of a shadowed name; limited by resolving in the enclosing function first.

### (5) Size

`ui_errors.py`: new `_error_source(path, lines, i) -> set[str] | None` (~40 lines: root identifier, `useMutation`/`useQuery`/hook definition scan, `try`/`catch` pairing), check in `find_ui_text` next to `in_scope` (~5 lines); `fn_usecases._with_ui_texts` passes `ui_fns` names and the trigger file for ordering (~10 lines). Medium-small.

## F. Feature-map CRUD letter (item 48: change password shows R on Owner)

### (1) Code shape

```python
# core/auth/routes.py:496-505  helper return annotation
async def _lock_owner_session(request, session, stale_session, csrf_token, *, ...) -> tuple[Owner, AuthSession]:
# core/auth/routes.py:667-676  (change_password)
    owner, auth_session = await _lock_owner_session(
        request, session, auth_session, csrf_token, owner_wait_seconds=OWNER_LOCK_WAIT_SECONDS
    )
    ...
    owner.password_hash = await asyncio.to_thread(hash_password, body.newPassword)
```

### (2) Where it goes wrong

The map letters come from `fn_diagrams.uc_effects` (steps `write`/`read`). UC-AUT-10 has a read of Owner (`get_active_account`) and writes of AuthSession only; no Owner update fact. `parsers.sniff_writes` (O4 `_SET_ATTR`) sees `owner.password_hash = ...` but `_class_of_var` (`parsers.py:338-345`) (a) matches only `owner =` / `owner: T =`, not a tuple target `owner, auth_session =`, and (b) knows the class only from `_READ_OF` (`select(X)`, `.get(X, ..)`) or `_NEW_OF`, not from a helper's return annotation. So no `data.effect` update, and the LLM extraction missed it too.

### (3) Smallest general rule

In `_class_of_var`: accept a tuple/list target (`a, b = ...`, also with `await`) and note the position `k` of `var`; when the right side is a call `[await] g(..)`, resolve `g` to one function (same file first, then the import table already built for `compute_type_uses`) and read its return annotation: `C`, `C | None`, `Optional[C]`, `"C"`, or `tuple[.., C, ..]` at position `k`. Use `C` only if it is a known entity (a `data.entity` fact or an ORM model class name), else no fact. Then `owner.password_hash = ..` gives `update Owner`, the map edge becomes `R/U` (fn_diagrams keeps the solid edge when letters other than R exist).

### (4) What it could wrongly remove/add

Adds an update where the annotation is wrong (a helper annotated `-> Owner` that returns a detached DTO copy): the write then does not persist. Limit to entity classes that are ORM models (declared with a table), and to assignments not followed by `return` of a new object. No removal.

### (5) Size

`parsers.py::_class_of_var` + a small return-annotation reader (~30 lines; parse the `def` header lines with `ast` like `reach._parse`). Small.

## G. Lifecycle pages (L2, L3, L5, L6, L7, and `ANY --> complete/running/succeeded`)

### (1) Code shape (`core/auth/`)

```python
# deletion_worker.py:85-96  (process_account_deletion)  status -> running
                operation = await session.get(AccountDeletionOperation, operation_id)
                if operation is None or operation.status == "succeeded":
                    return False
                ...
                operation.status = "running"
# deletion_worker.py:112-125  the only call of finalize_account_erasure
                if (operation is None or operation.phase != phase or operation.cursor != cursor
                        or operation.status != "running"):
                    raise RuntimeError("Account deletion checkpoint changed during cleanup")
                if progress.complete:
                    await finalize_account_erasure(session, operation)
                else:
                    operation.phase, operation.cursor = progress.phase, progress.cursor
# deletion_worker.py:53-54  (finalize_account_erasure)  no status/phase test in this function
    operation.status = "succeeded"
    operation.phase = "complete"
# deletion_worker.py:130-136  status -> failed
                if (operation is not None and operation.status in {"queued", "running"}
                        and operation.phase == phase and operation.cursor == cursor):
                    operation.status = "failed"
# deletion_cleanup.py:201-238  phase order is a dispatch on the CURRENT phase that passes the NEXT one as data
    if phase == "queued":
        phase = "auxiliary"
    if phase == "auxiliary":
        return await _run_paged_stage(lambda: ..., "auxiliary_cleanup_failed", phase, "remote")
    if phase == "remote": ... "graph"   ...  "storage" ... "shared"
    if phase == "shared":     return await _erase_shared_stage(factory, scope, cursor)
    ...  "database", "references", "verify"
```
`phase` is `String(64)` with default "queued" (`deletion_models.py:36`), no enum; status has the enum `failed/queued/running/succeeded`.

### (2) How transitions are found today

- Source facts: LLM `rule.state_transition` with an optional `from` (BR-ACC-39 `[] -> running`, BR-ACC-40 `[] -> succeeded`, BR-ACC-38 phase `[] -> complete`, BR-ACC-41 `[queued, running] -> failed`), plus `parsers.sniff_assigns` (`parsers.py:640-722`) which by design emits "any state -> literal" for `var.status = "x"` (no `from`).
- `fn_rules._transition_rules` groups them; `fn_rules.build_state_machines` (463-528) turns an empty `from` into `{"from": None}`; `render_state_diagram` (`fn_rules.py:589-595`) draws `state "[any]" as ANY` and `ANY --> x`.
- `fn_pages.lifecycle_page` (755-794) builds records `The state changes from any state to <to> in: ...` and sends them to the model (`self._part`), which writes "success is reachable from any state", "does not need to pass through intermediate states", "each request it handles is marked complete in that run". So L2, L3, L5-L7 all come from `from = None` being rendered as "any".

### (3) The proposed rule, evaluated

Rule: from-set of an assignment `<o>.<f> = "<lit>"` = the states allowed by tests on `<o>.<f>` that dominate the assignment in the same function: the assignment is inside the then-branch of `if T`/`elif T`, or follows `if T: return/raise/continue` (T negated), with no rebinding of `<o>` and no other write to `<o>.<f>` in between. T forms: `== lit`, `!= lit`, `in {..}`, `not in {..}`, `is None` on `<o>` (ignored), joined by `and`/`or` (an early exit on `A or B` gives `not A and not B`). The set is intersected with the field's enum (if any); self-loops dropped. When no test constrains `<o>.<f>`: no from-state, no `ANY` edge, no sentence about the origin.

| Assignment | Same-function rule | With one caller hop (see below) | Truth (code) |
|---|---|---|---|
| status := running (`:96`) | early exit `operation.status == "succeeded"` -> {failed, queued, running}; drop self-loop -> queued, failed | same | queued/failed (L6 fixed) |
| status := failed (`:136`) | `status in {"queued","running"}` -> queued, running | same | same (already right) |
| status := succeeded (`:53`, in `finalize_account_erasure`) | none -> no origin (L7: no `ANY` edge, no "from any state") | single caller, call under `status != "running"` raise -> running | running (only via finalize) |
| phase := complete (`:54`) | none -> no origin (L5 edge gone; L2 sentence has no material) | caller test `operation.phase != phase` (a variable, not a literal) -> none | verify -> complete, via the dispatch table |
| phase order queued -> auxiliary -> ... -> verify (L3) | not found (the next phase is an argument of `_run_paged_stage(.., phase, "remote")` that flows back as `progress.phase`) | not found | needs value flow through a returned object |

Verdict: the rule is sound and fixes L5, L6, L7 and the three new sentences; with the one-hop extension it also gives `running --> succeeded`. Extension, stated precisely: if the assigning function has no constraining test and its receiver `<o>` is a parameter, and every walk/caller call site passes a name bound to the same object and lies under a constraining test of `<name>.<f>` in the caller (same dominance definition), use the caller's set (intersection over callers; one caller here). L2/L3 (the phase order) have no sound static rule at this size: the next phase is data returned through `progress.phase`. Honest fallback: list the phase values the code compares/assigns (`queued, auxiliary, remote, graph, storage, shared, database, references, verify, complete` are all literals in `phase == "..."` tests and the `_run_paged_stage` arguments) as states without edges, and say "the order of these phases is decided in `erase_account_data` (deletion_cleanup.py:201-238); not drawn".

Also required for honesty: `lifecycle_page` records must not say "from any state" (`fn_pages.py:777`): with no origin, the record is "The state is set to <to> in: <use cases>." and the "Changes of State" prose for transitions should be template-only (the model added three false sentences from one record each).

### (4) What it could wrongly remove

- A real "from any state" transition (a reset that really runs from every state) loses its `ANY` edge; the page then says only "set to X", which is still true. No false statement is added.
- The dominance test ignores tests on aliases (`s = o.status; if s == ..`); then no origin is drawn (safe direction).
- A test in a different transaction (read, commit, re-read) would be counted as dominating although the row may change between; restrict to tests on the same `<o>` binding with no `commit()`/`refresh(`/re-get between test and assignment, else no origin.

### (5) Size

New `parsers.transition_origins` or a `reach.py` helper on the parsed function (~70 lines: assignment finder, dominance walk over `ast` parents incl. early exits, set algebra on literals); one-hop caller extension (~30 lines, reuses `Reach.call_node`); `fn_rules.build_state_machines` uses the code from-set and keeps `None` without `ANY` (~10 lines); `render_state_diagram` draws a target with no origin as a plain state (no edge) (~5 lines); `fn_pages.lifecycle_page` template records (~10 lines). Medium.

## H. Lost facts (h1, h2, h3)

### h1. BR-GEN-02 (password mismatch) no longer on the "Confirm new password" mock field

Code (`apps/web/src/modules/account/change-password-dialog.tsx`):
```tsx
72      mismatch: confirm.length > 0 && confirm !== next,          // inside the dialog's state hook (returned object)
127-134 <PasswordInput id="cp-confirm" ... aria-invalid={mismatch} value={confirm} ... />
        {mismatch && (<span id="cp-confirm-error" className="error" role="alert">{t('password.mismatch')}</span>)}
```
`account.json:27` `"password.mismatch": "The passwords do not match."`. Rule BR-GEN-02: `target "confirm"`, `constraint "custom"`, `enforced_at ["ui"]`, `message "password.mismatch"` (the KEY), `statement "Password.mismatch"`.

Two filters in `fn_mock.build_mock` drop it:
1. `own = [r for r in rules_for_inputs(..) if r.id in screen_rules]` (`fn_mock.py:221`), with `screen_rules` = rules of the use cases this screen triggers (V2). UC-AUT-10's `rules` does not contain BR-GEN-02: its walk holds `useChangePassword`, `clear`, `reset`, not the state hook that holds line 72, and `inputs` is `[]` (a call entry), so neither `on_walk` branch fires.
2. `_one_per_kind` drops a rule whose statement is "bare" (`_bare`: no space) (`fn_mock.py:171-184`); "Password.mismatch" is the unresolved key.

Rules (both sound, small):
- A `ui`-layer validation fact whose file is the screen's own file (or a function of it) and whose `target` normalises to the field's name belongs to that field, without the use-case filter (the screen owns its client checks). Use-case filter stays for api/domain rules.
- When a rule's `message` is a catalogue key that `labels.fact_for_key` resolves, the message and statement are the resolved text ("The passwords do not match."), so it is no longer "bare". This is in `fn_rules._validation_rules` / `_guard_rules` (where `message` is set) or at the latest in `fn_phrase` before `_bare` is tested.
Could wrongly add: a UI check of another form in the same file whose target has the same name (two dialogs in one file); acceptable (same file, same name). Size: ~15 lines in `fn_mock`, ~10 in `fn_rules`.

### h2. Checkbox disabled condition dropped with the fake "Mark" button

Code (`apps/web/src/modules/tasks/task-list.tsx:182-185`):
```tsx
<Checkbox checked={task.status === 'done'}
  disabled={isAdminViewer || toggleMutation.isPending}
  onCheckedChange={(checked) => toggleMutation.mutate({ task, done: checked === true })} ... />
```
The mock row is `| Mark {title} {state} | checkbox | — | — |` (`fn-feature--cap-3f0d8680.md:213`). In `fn_mock.build_mock` enable conditions are looked up only for actions (`conditions` keyed by action key/handler, 228-240). The `ui.enable_condition` fact was matched to the old "Mark" action that wave W removed (no button from a field label); fields never read conditions.

Rule (sound, small): read the `disabled={<expr>}` (and `readOnly`, `aria-disabled`) prop from the element that carries the field. `parsers.sniff_controls` already isolates that element text (`element = text[:starts[1]]`, `parsers.py` T1 block); store `attrs["disabled_when"] = <expr>` there, and `fn_mock` prints it in the "Rule or condition" cell of the field row, as it does for buttons. Fallback when `sniff_controls` did not run for the field: an `ui.enable_condition` fact whose lines lie inside the field fact's element range (±3 lines) attaches to the field. Could wrongly add: none (the prop is on the element). Size: ~10 lines in `parsers.py`, ~5 in `fn_mock.py`, `MockField` gets one field.

### h3. Limits cut from the feature prose

Where constraints live: every limit is a `Rule` (`fn_rules.Rule`) with `cls "validation"`, `source "validation"`, `target`, `constraint` (`min_length`, `max_length`, `min`, `max`, `range`, `required`, ...), `values` per layer and `enforced_at`, built by `fn_rules._validation_rules` from `rule.validation` facts; the rules page lists them (e.g. BR-TAS-01 cursor max 512 api; BR-TAS-02 description max 10000 api+ui; BR-AUT-05 `next` min 12 ui; BR-GEN-20 password range 12-128 domain; BR-AUT-07 login password min 1 api). `fn_phrase.STANDARD_CONSTRAINTS` already has templates (`rule_max_length`, `rule_min_length`, ...), and `fn_phrase.field_label` turns a target into the field's UI label.

So yes, a table can be built by code, no model: on the feature page, "Field limits": one row per (field label, constraint kind) for the capability's validation rules with a standard constraint, columns Field | Limit | Where checked (ui/api/domain/db) | Rule. Value per layer from `values`; when layers differ, print both (`ui 12, domain 12-128`) and the existing `inconsistency` flag. Sort by field. This restores 10,000 / 12 / 512 as checked statements instead of model prose. Could wrongly add: a rule of a type the feature does not use (cap assignment of `GEN` rules); limit rows to rules whose cap is the feature's or that are attached to one of its use cases (`uc.rules`). Size: ~35 lines in `fn_pages` (feature page section), no new data.

## N. New vague items

| Item | Code shape | Where produced | Smallest general rule | Risk | Size |
|---|---|---|---|---|---|
| UC-AUT-07 Goal cell "The system checks that the request does not break this rule: _PASSWORD_INCORRECT." | `core/auth/routes.py:68` `_PASSWORD_INCORRECT = {"message": "Password is incorrect", "code": "password_incorrect"}`; `:645` `raise HTTPException(status_code=403, detail=_PASSWORD_INCORRECT)` | (a) `fn_phrase.phrase_use_case` (819-826): when the model goal is rejected, `goal_fb` = template of the result step, else the primary write, else the LAST firm step: here a `check` step. (b) The guard's `message` attr is the constant's NAME; `_plain_text` prints it. | (a) The goal fallback never uses a `check`/`validate_input` step: result, else primary write/transition/notify, else "<actor> <title>." (b) When a guard message/detail is an UPPER_CASE identifier, resolve the module constant with `ast`: a string literal -> message; a dict literal -> its `"message"`/`"detail"` value as message and `"code"` as code (`ui_errors._consts` already reads such constants by regex). | None: a constant that is not a literal stays unresolved and then is treated as a code (M5), never printed. | ~5 lines in `fn_phrase`; ~20 lines where guard attrs are built (`parsers._guard_exit` / `fn_rules._guard_rules`). Small. |
| F: auth prose "- … - …" on one line | Model answer for "What It Is For" was a bullet list. | `fn_pages.llm_part` (133-164): splits each answer line into sentences and returns `" ".join(out)`; a leading `- ` stays in the sentence, the lines are glued. | Strip a leading list marker (`^\s*(?:[-*+]|\d+[.)])\s+`) from each answer line before the sentence split (the page wants a paragraph); or, if the section should keep bullets, join lines that started with a marker with `"\n"` and keep the marker. | None. | 1-3 lines. Trivial. |
| UC-GOA-01/03 Goal = template ("The system creates Goal." / "The system updates Goal.") | slice13 had a model sentence ("Users with workspace write access create an owner goal ..."). | `fn_phrase.phrase_use_case` 823-826: the model goal is replaced by `goal_fb` when `slot_check` fails, it mentions a conditional-effect entity (`only_cond`), or `mentions_generic_actor`. The run does not record which test failed (`slice15-functional_run_report.json` has only `templates_used`). | First record the reason per use case in the run report (cheap, needed to know). Independent of that, a better fallback built by code: "<actor> <title, lower-cased first word>; the system <op verb> the <entity> (<inputs>)" from slots already in `allowed` (no new facts). | None (template only). | ~10 lines + report field. |
| UC-TAS-05 step 5 "The system verifies task." | `modules/tasks/public.py:599-600` `if task is None: raise TaskMissing` (no message; the 404 comes from the route remap) | Check step (kind `condition`, `subjects ["task"]`) with no message -> template "verifies {subject}" (`fn_phrase` check templates). | Template by condition form, from `guards.guard_form` (already computed as `rule_info.form/condition`): reject on `<x> is None` / `not <x>` -> "checks that the <x words> exists"; `<x> != <y>` -> "checks that <x words> matches <y words>"; anything else stays as today. When the row was remapped, add its message ("... exists (otherwise: Task not found)"). | A `None` test that means "not provided" rather than "not found" (optional parameter). Restrict to `<x>` bound in the same function from a DB read (`session.get/scalar/execute`), as here (`task = await session.scalar(select(Task)...)`). | ~20 lines in `fn_phrase` templates/slots. Small. |
| UC-TAS-01 step 7 "The system recalculates completed at." | `modules/tasks/public.py:438` `completed_at=datetime.now(UTC) if payload.status == "done" else None,` inside `Task(..)` | `fn_phrase._step_slots` `calculate` (516-526): target without a `.` is printed as `ident_words(target)`. The rule statement (`_calc_statement`, `calc_cond` template "{target} is {then} when {cond}, otherwise {other}") is not used in the step. | (i) Qualify the target with the constructor/receiver entity (`Task(..)` kwarg or `task.completed_at =`) and use `field_label` when a UI label exists ("Task completion time" only if the catalogue has it; else "Task completed at"). (ii) For an `a if c else b` expression, render the step with the existing `calc_cond` template (then = `now`/`empty` for `datetime.now(..)`/`None`, cond via the same literal-compare wording as guards: `status is "done"`). | A wrong entity when the kwarg belongs to a non-entity call; only when the call/receiver is a known entity. | ~25 lines in `fn_phrase` (reuse `_calc_statement`). Small. |


---

## M. Navigation diagram empty; control sniffer only 1 hit

### M-a Navigation

**(1) Code shape.** The real navigation in the slice's included dirs is only in account files:
- `apps/web/src/modules/account/deletion-status.tsx:81` `<Link href="/privacy">`
- `apps/web/src/modules/account/user-menu.tsx:123` `<Link href="/onboarding">`, `:126` `<Link href="/knowledge/memory">`
- `account-deletion.tsx:52` `<a href="/api/v1/exports/json" download>` is an API download, not navigation.

The tasks and goals modules have no `router.push`, `navigate` or `<Link>`. All other navigation sits outside `included_dirs`: `app/(public)/login/page.tsx:282,321` `router.replace('/setup' | '/dashboard')`, `setup/page.tsx:53`, `invite/invite-accept.tsx:129,162,236,280`, `settings/global/page.tsx:105`, and `(redirects)/*/page.tsx` `redirect(...)`.

**(2) Where the proof fails.**
- `fn_pages.nav_edges` (fn_pages.py:556-572) and `fn_usecases.screen_graph` (fn_usecases.py:136-151) build edges only from `ui.navigation` facts. There is no static sniffer for them; they come from the LLM only.
- The target must also resolve through `_route_component` (fn_usecases.py:125-133), which needs a `ui.route` fact whose key equals the target path. The `ui.route` facts come only from `app/**/page.tsx`, and those files are outside the slice.
- In slice15 the wiki JSON has 0 `ui.route` and 0 `ui.navigation` facts. In full4 it has 0 `ui.route`. So even an LLM-extracted `/privacy` edge would have `dst=None` and would be dropped by `if src and dst` (fn_pages.py:567).
- Result: the empty diagram is correct for tasks and goals. For account, the edges exist in code but cannot be resolved.

**(3) Rule.**
- (i) A static `ui.navigation` sniffer, path-local:
  - It matches a string-literal path in `<Link href="/x">`, in `<a href="/x">` (skipping `/api/` and anchors with `download`), in `router.push|replace("/x")`, in `navigate("/x")`, and in `redirect("/x")`.
  - It records `to=/x`, plus `screen` = the enclosing `ui.screen` of the file, and `fn` = the enclosing function.
- (ii) When `_route_component` finds no route, draw `to` as an external path node (label `/privacy`) instead of dropping the edge. Only do this when there are no `ui.route` facts for that path at all. If a route fact exists but has no component, keep dropping the edge.

**(4) Could remove or mislead.**
- Template-literal or variable targets (`router.push(\`/tasks/${id}\`)`) are skipped; this loses edges but never invents one.
- An external node for a path that is really served by a screen outside the slice is shown as a URL rather than a screen. That is honest.
- `<a href>` to an external site (`https://`) must be excluded, because the rule requires a leading `/`.

**(5) Size.** ~40 lines in parsers.py (a regex sniffer modelled on `sniff_controls`), plus ~8 lines in `nav_edges`/`screen_navigation` for the external node. Medium.

### M-b Control sniffer

**(1) Code shape.** `apps/web/src/modules/account/change-password-dialog.tsx:123-131`:
```tsx
<Label htmlFor="cp-confirm">{t('confirmNewPassword')}</Label>
<PasswordInput
  id="cp-confirm"
  autoComplete="new-password"
  aria-invalid={mismatch}
  ...
  value={confirm}
```

**(2) Where it fails.** `parsers.sniff_controls` (parsers.py:871-901) with `_CONTROL_RULES` (parsers.py:861-868):
- The name hit works: `value={confirm}` matches field `confirm`.
- The element text is `<PasswordInput id=... value={confirm} ...>`. No rule matches it, because password is only detected by `type="password"`, and the docstring says "a wrapper component is not looked through".
- `<Checkbox`/`<Switch`/`<Select`/`<DatePicker` already match by tag name, so most other UI-kit wrappers are covered. The miss class is a wrapper whose name is not in the table (PasswordInput, and any `*Input` that sets `type` internally).
- The other reasons for the low count (from the code, not fully counted):
  - Fields where the LLM already set a non-text control are skipped by design (line 877).
  - Fields whose `name` differs from both `id` and the `value={}` variable get no hit. One example (unverified for the remaining fields) is the id `cp-confirm` vs a field named `confirmNewPassword`.

**(3) Rule.** Add tag-name suffix rules alongside the existing ones:
- `<\w*Password\w*\b` → password
- `<\w*(?:TextArea|Textarea)\b` → textarea
- `<\w*NumberInput\b` → number

This is general: a component whose name contains the control kind is that kind. Optionally resolve the wrapper one import hop to its inner `<input type=...>`; that is sound but larger.

**(4) Could remove or mislead.**
- A component named `PasswordStrengthMeter` is not an input. It would only be reached if it carried the field's `name`/`id`/`value`, and a meter rarely has `value={password}`. If one does, the result is a wrong "password" control on a password field, which is nearly harmless.
- Nothing is removed; the rule only changes the control of text/empty fields.

**(5) Size.** 3 regex lines in `_CONTROL_RULES`, so small. The one-hop resolution is ~30 lines, medium.

---

## Ranked list

**Sound and cheap** (each is a few to ~30 lines, path-local, removes no correct statement)
1. B1a: `fact_classes` includes sniffed guards in validator methods.
2. B5: a handler that does not raise and does not read the exception variable counts as Swallow.
3. D-33: the `on_walk` by-name branch requires `f.fn` on the walk (drops BR-GEN-20 bare-target rules).
4. D-37: `_step_slots` uses `_txt`, not a list repr. D-1: a non-enum transition is rendered as a write.
5. F: `_class_of_var` handles tuple targets and the `-> tuple[...]` return annotation.
6. H-h1: a bare rule from an unresolved key; fix in the `screen_rules` filter and key resolution. H-h2: read the `disabled={}` prop. H-h3: a Field limits table built from validation Rules.
7. N: the goal fallback skips check-only steps and constants; `llm_part` joins bullets with "\n"; record the rejection reason; fix the `task is None` wording; humanize the "completed at" field.
8. B3: carry the Remap into the step slot, and into the catalogue when all rows agree.
9. B2: `hasattr(x, "m")` is true when x is annotated with a type that has `m` and `m` is used unconditionally.
10. E: bind the tested error root to the walk's client functions; prefer the trigger component.
11. M-b: tag-name suffix control rules (`*Password*`, `*Textarea`, `*NumberInput`).
12. A1-a: Attribute shape from the schema `Field(max_length)` at the framework boundary, plus BoolOp join and loop-append bound (fixes item 19 and A2).
13. C wording: template-only conditional write, with fields and gate.
14. G dominance rule (fixes L5-L7); make lifecycle records template-only and drop the "any state" text.

**Sound but large**
1. A1-b: DB CHECK bounds (items 41-44).
2. B1b: the inner TaskCreate guard needs data flow (fallback: merge it into the outer row).
3. B4: app-level `@app.exception_handler` resolution in MRO order (gives Remap 500, UI key `proposal.acceptFailed`).
4. D-29: early-return dominance plus a per-edge except-handler verdict.
5. G one-hop caller extension (running → succeeded).
6. M-a: a static `ui.navigation` sniffer plus an external-path node fallback.
7. M-b one-import-hop wrapper resolution.

**No sound static rule** (fallback: mark or drop, never guess)
1. A1 R3 (bound on stored data): label it "check on stored data".
2. A3, R4, item 60 (pre-empted rule): mark it "normally pre-empted by E#".
3. C removal (fresh uuid7, stale progress): keep the conditional wording; do not remove it.
4. G phase order L2/L3: list the phase states without edges.
