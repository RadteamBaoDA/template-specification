### Task 19: Business rules merge and entity lifecycles (FA §4.3, §4.4)

`difficulty: normal` — merge keys, classes and numbering are fixed by FA-RUL and PC-22.
Checks covered: AC-76, AC-77; golden `rules`, `state_machines`, `functional_unknowns`.

**Files:**
- Create: `api/services/wiki/understanding/fn_rules.py`
- Test: `tests/backend/understanding/test_und_fn_rules.py`

**Interfaces:**
- Consumes: `Understanding`, `Fact`, `Brief`, `Unknown` (Tasks 1, 8); `norm_ws`, `norm_name`.
- Produces:
  - `STATUS_RE = re.compile(r"(?i)status|state|stage|phase")`; `LAYER_ORDER = ["api", "domain", "db", "ui"]` (message preference); `CLASS_ORDER = ["validation", "authorization", "state", "calculation", "integrity"]`; `SOURCE_ORDER = ["validation", "guard", "transition", "calculation"]`.
  - `norm_target(t: str) -> str` — last `.` segment, lower case, `_` removed (`orders.customer_name` → `customername`).
  - `class Rule(BaseModel)`: `id: str = ""`, `cap: str`, `cls: str`, `source: str`, `merge_key: str`, `target: str | None = None`, `constraint: str | None = None`, `enforced_at: list[str] = []`, `values: dict[str, Any] = {}`, `message: str | None = None`, `condition_text: str | None = None`, `subjects: list[str] = []`, `entity: str | None = None`, `field: str | None = None`, `from_: list[str] = Field([], alias="from")`, `to: str | None = None`, `facts: list[str] = []`, `inconsistency: bool = False`, `statement: str = ""` (`model_config = ConfigDict(populate_by_name=True)`; dump with `by_alias=True`).
  - `entity_of_target(u, target: str) -> str | None` — `data.entity` with a field whose `norm_target(field name)` equals `norm_target(target)`, or whose `attrs.table` equals the part before the last `.` of a column target; `"Order.total"` → `Order` (prefix equals an entity name).
  - `rule_capabilities(u, brief, rule) -> list[str]` — codes of capabilities whose `entities` contain the rule's entity (validations/calculations via `entity_of_target`, transitions via `entity`), else whose entries' `reach` contains the `fn` of one of the rule's facts; sorted unique.
  - `merge_rules(u: Understanding, brief: Brief) -> tuple[list[Rule], list[Unknown]]` (FA-RUL-01..05, PC-22):
    - validations by `(norm_target, constraint)`: `enforced_at` sorted, `values[layer] = attrs.value` when present, `message` = first message by `LAYER_ORDER`; `target` = the normalized target; `inconsistency` when two layers hold different values or `enforced_at == ["ui"]` → `Unknown(kind="rule_inconsistency", subject=f"{target}:{constraint}", status="open", evidence=fact ids)`;
    - guards by `(norm_ws(condition_text).lower(), message)`; class `state` when a subject matches `STATUS_RE`, `authorization` when a subject equals an `auth.role` key or is `currentUser`/`principal`, else `validation`;
    - transitions by `(entity, field, from, to)`, class `state`; calculations by `target`, class `calculation`; a validation enforced only at `db` → class `integrity`;
    - `merge_key`: validation `f"{target}:{constraint}"`, guard `f"{condition}|{message}"`, transition `f"{entity}.{field}:{'|'.join(from)}->{to}"`, calculation `target`;
    - `cap` = the single code from `rule_capabilities`, else `GEN`; ids per cap `BR-<cap>-<nn>` (2 digits) after sorting by `(CLASS_ORDER, SOURCE_ORDER, merge_key)`;
    - unknown ids continue the Brief numbering (`unk-rule_inconsistency-<n>`).
  - `class StateMachine(BaseModel)`: `entity, field, states: list[str], initial: str | None, transitions: list[dict]` (`{"from": str | None, "to": str, "use_cases": list[str], "rule": str}`), `final: list[str]`, `no_incoming: list[str]`.
  - `build_state_machines(u, rules) -> list[StateMachine]` — per entity field whose type is a `data.enum` key or whose name matches `STATUS_RE`: states = sorted enum values (else sorted literals of transitions); initial = field `default`, else the `default` of the column of the entity table with the same `norm_name`; one transition per (rule, from value) — a rule without `from` gives `from=None`; `final` = states without outgoing transitions (sorted); `no_incoming` = states without incoming transitions, excluding the initial state.
  - `label_transitions(machines, use_cases) -> None` — `use_cases` of a transition = ids of use cases whose `rules` contain its rule id (filled after Task 20).
  - `render_state_diagram(sm, titles: dict[str, str]) -> str` — ```` ```mermaid ```` + `stateDiagram-v2`, `[*] --> {initial}`, `{from} --> {to} : {titles joined ", "}` sorted, a `None` from drawn from `state "[any]" as ANY` / `ANY --> {to}`.

- [ ] **Step 1: Write the failing tests**

```python
async def test_fixture_rules_golden():                                 # AC-76
    u, _, _ = await fixture_understanding()
    rules, unknowns = merge_rules(u, u.brief)
    got = [r.model_dump(by_alias=True, exclude_none=True) for r in rules]
    for want, have in zip(GOLDEN["rules"], got, strict=True):
        assert {k: have.get(k) for k in want} == want
    assert [[k.kind, k.subject] for k in unknowns] == GOLDEN["functional_unknowns"]

async def test_fixture_state_machine():                                 # AC-77
    u, _, _ = await fixture_understanding()
    rules, _ = merge_rules(u, u.brief)
    sm = build_state_machines(u, rules)
    want = GOLDEN["state_machines"][0]
    assert (sm[0].states, sm[0].initial, sm[0].final, sm[0].no_incoming) == (want["states"], want["initial"], want["final"], want["no_incoming"])
    assert [(t["from"], t["to"]) for t in sm[0].transitions] == [("PENDING", "APPROVED")]
    d = render_state_diagram(sm[0], {})
    assert "[*] --> PENDING" in d and "PENDING --> APPROVED" in d and d.count("-->") == 2

def test_ui_only_rule_and_gen_capability():
    # validation "ui:note.max_length" (ui only); guard reached from entries of two capabilities
    ...
    assert any(k.subject == "note:max_length" for k in unknowns)
    assert next(r for r in rules if r.source == "guard").id.startswith("BR-GEN-")

def test_transition_without_from():
    ...
    assert "ANY --> CLOSED" in render_state_diagram(sm, {})

def test_ids_deterministic():                                          # AC-83 part
    assert [r.id for r in merge_rules(u, b)[0]] == [r.id for r in merge_rules(shuffled(u), b)[0]]
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_rules.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `fn_rules.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

