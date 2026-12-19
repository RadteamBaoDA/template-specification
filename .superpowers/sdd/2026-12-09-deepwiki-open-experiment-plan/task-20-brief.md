### Task 20: Use cases — candidates, fields, step grammar, exceptions (FA §4.1)

`difficulty: hard` — DFS event order and slot rules drive H2.
Checks covered: AC-74, AC-81 (backend-only), AC-83 (ids stable); golden `use_cases`; Review Focus 7.

**Files:**
- Create: `api/services/wiki/understanding/fn_usecases.py`
- Test: `tests/backend/understanding/test_und_fn_usecases.py`

**Interfaces:**
- Consumes: `Understanding`, `Entry`, `Brief` (Tasks 1, 8); `Rule`, `norm_target`, `STATUS_RE` (Task 19); `resolve_action_handler`, `norm_http_path` (Task 5); `text_for_key` (Task 7).
- Produces:
  - `STEP_ORDER = {"actor_action": 1, "validate_input": 2, "check": 3, "read": 4, "calculate": 5, "write": 6, "transition": 7, "notify": 8, "publish": 8, "call_external": 8, "result": 9}`.
  - `class Step(BaseModel)`: `id: str`, `type: str`, `slots: dict[str, Any]`, `facts: list[str] = []`, `evidence: list[str] = []` (labels), `exact: bool = True`.
  - `class UCException(BaseModel)`: `id: str`, `kind: Literal["guard","validation","permission","error_handler"]`, `rule: str | None = None`, `field: str | None = None`, `condition: str = ""`, `outcome: str`, `no_data_change: bool`, `facts: list[str] = []`, `evidence: list[str] = []`.
  - `class UseCase(BaseModel)`: `id: str`, `kind: Literal["command","query"]`, `cap: str`, `handler: str | None = None` (qualified), `entries: list[str]`, `screen: str | None = None`, `entity: str | None = None`, `actors: list[str]`, `trigger: dict[str, str]`, `inputs: list[str] = []`, `preconditions: list[dict] = []`, `steps: list[Step] = []`, `exceptions: list[UCException] = []`, `postconditions: list[dict] = []`, `rules: list[str] = []`, `confidence: str = "confirmed"`, `notes: list[str] = []`, `title: str = ""`, `goal: str = ""`, `reach: list[str] = []`.
  - `screen_graph(u) -> tuple[str | None, dict[str, list[str]]]` — root screen = component of route `/` (or of its `redirect_to` route); edges screen → screen from `ui.navigation` facts (source screen = `attrs.screen`, or the screen whose `.ts` file holds the fact; target = component of the route matching `attrs.to` after replacing `:x` segments by `{}` on both sides).
  - `nav_path(root, graph, screen) -> list[str]` — BFS shortest path, neighbours in sorted order; `[root]` when equal; `[]` when unreachable.
  - `walk(u, handler_id, rules) -> list[tuple[str, Fact | Edge]]` — DFS from the handler over call and link edges (each function visited once); in each function the events are its facts (kinds `rule.guard, data.effect, rule.calculation, rule.state_transition, notify.send, messaging.producer, contract.http.consumes`) and its outgoing edges, sorted by `(line, 0 for facts / 1 for edges, STEP_ORDER of the fact's step type)`; an edge recurses into its target at that point (PC-20).
  - `build_use_cases(u: Understanding, brief: Brief, rules: list[Rule]) -> list[UseCase]` — FA-UC-01..05 with these code rules:
    - candidates: write `ui_action` entries grouped by handler → command; read-only `ui_action` entries grouped by screen → query (`entity` = the entity with the largest summed weight, `title` slot `"View/Search {entity}"`); `endpoint` entries → command with actor `External client`; `job` → actor `Timer`; `consumer` → actor = `attrs.broker` or `Message producer`;
    - capability = the capability containing the entry; ids per capability: commands by handler qualified name, then queries by screen key (PC-21) → `UC-<code>-<nn>`;
    - `actors` = sorted subjects of `auth.permission` facts whose object is the action key, the screen key, the qualified name of an endpoint handler in reach (a function in reach that is the handler of a `contract.http.provides`), or that handler's class name; none → `Any authenticated user` if an `auth.filter` fact exists, else `User (not determined)`;
    - `trigger = {"screen": screen, "label": text of the action's label_key (or label)}`; `inputs` = `attrs.name` of the screen's `ui.field` facts in line order when the action has `attrs.form`, else `[]`;
    - preconditions in this order: `{"kind": "permission", "roles": actors}` when permissions exist; `{"kind": "navigation", "path": nav_path(...)}` for screen use cases when the path is non-empty; `{"kind": "state", "entity", "field", "values"}` = sorted `from` values of transition rules in reach (only when a status guard or a transition is in reach); `{"kind": "enable", "condition": …}` per `ui.enable_condition` of the action;
    - steps: `actor_action {actor, label, screen, inputs}`; `validate_input {rules}` = ids of validation rules with `norm_target` in the normalized inputs and `enforced_at ∩ {ui, api}` non-empty (sorted ids), only when non-empty; then events of `walk`: non-status guard → `check {rule, subjects}`; status guard → no step (PC-20); `data.effect` read of an entity other than the use case's primary entity → `read {entity}`; calculation → `calculate {target, rule}`; create/update/delete effect → `write {entity, op}`; transition → `transition {entity, from, to}`; `notify.send` → `notify {channel}`; `messaging.producer` → `publish {topic}`; consumes without an outgoing link → `call_external {system: method + path}`; finally `result {screen: component of the handler's ui.navigation target, message: text of the handler's success/info ui.message}` when either exists;
    - adjacent steps of the same type merge (slots become lists for `entity`); more than 12 steps → all `check` steps merge into one `check {count: n, rules: [...]}`; ids `S1…`;
    - exceptions: guards in walk order `{kind: guard, rule, condition, outcome: message, no_data_change: the guard comes before every write step}`; validations with a message on inputs merged by normalized field, `outcome` = messages joined `"; "` in rule-id order, `no_data_change` true; one `permission` (`outcome "denied"`, true) when actors come from permissions; one `error_handler` per handler `ui.message` with severity `error` (`no_data_change` false); at most 15 (the rest counted in `notes` as `"+N more in the rule catalogue"`); ids `E1…`;
    - postconditions: `write`, `transition`, `notify`, `publish`, non-GET `call_external` steps as `{"kind": type, …slots}`;
    - `rules` = sorted ids of rules having a fact whose `fn` is in reach, plus the validate_input ids; `confidence` = `inferred` when any step fact or walked edge is `inferred`; truncated entry → note `"flow may be incomplete"`.
  - `primary_entity(uc_entries) -> str | None` — largest summed weight, ties alphabetical.

- [ ] **Step 1: Write the failing tests**

```python
async def test_fixture_use_cases_golden():                              # AC-74
    u, _, _ = await fixture_understanding()
    rules, _ = merge_rules(u, u.brief)
    ucs = build_use_cases(u, u.brief, rules)
    for want, uc in zip(GOLDEN["use_cases"], ucs, strict=True):
        have = uc.model_dump()
        for k in ("id", "kind", "handler", "actors", "inputs", "preconditions", "postconditions", "screen", "entity", "entries"):
            if k in want:
                assert have[k] == want[k], (uc.id, k)
        if "steps" in want:
            assert [{"type": s.type, **{k: s.slots.get(k) for k in w if k != "type"}} for s, w in zip(uc.steps, want["steps"], strict=True)] == want["steps"]
            assert [{k: getattr(e, k) for k in w} for e, w in zip(uc.exceptions, want["exceptions"], strict=True)] == want["exceptions"]

def test_backend_only_use_cases():                                     # AC-81, Review Focus 7
    # endpoint POST /api/reports (handler ReportController.create → data.effect create Report), job.scheduled nightly in Cleaner.run
    ucs = build_use_cases(u_backend, build_skeleton(u_backend), [])
    assert [(uc.kind, uc.actors, uc.steps[0].type) for uc in ucs] == [("command", ["External client"], "actor_action"),
                                                                       ("command", ["Timer"], "actor_action")]
    assert all(uc.inputs == [] and uc.screen is None for uc in ucs)

def test_check_steps_merge_over_12():
    # handler walking 14 distinct non-status guards and one write
    ...
    assert len(uc.steps) <= 12 and next(s for s in uc.steps if s.type == "check").slots["count"] == 14

def test_ids_stable_after_rename():                                     # AC-83
    a = [uc.id for uc in build_use_cases(u, b, rules)]
    assert a == [uc.id for uc in build_use_cases(u, b, rules)]
    # renaming OrderListComponent#search → #find keeps the capability id (query use case id stays UC-ORD-03)
    ...
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_usecases.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `fn_usecases.py`.** Golden mismatch → fix the code; if the golden contradicts a rule here, stop and report.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

