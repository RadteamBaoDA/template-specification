### Task 21: Permission matrix and test scenarios (FA §4.5, §4.6)

`difficulty: normal` — table-driven generation.
Checks covered: AC-78, AC-79; golden `permission_matrix`, `scenario_counts`, `boundaries`, `covered`.

**Files:**
- Create: `api/services/wiki/understanding/fn_matrix.py`
- Test: `tests/backend/understanding/test_und_fn_matrix.py`

**Interfaces:**
- Consumes: `UseCase` (Task 20), `Rule` (Task 19), `Understanding`; `ident_words`, `text_words`, `stem`, `STOPWORDS`, `overlap`.
- Produces:
  - `class PermissionMatrix(BaseModel)`: `roles: list[str]`, `use_cases: list[str]`, `allowed: list[list[str]]`, `ui_only: list[list[str]]`, `statement: str | None = None`.
  - `build_matrix(u, ucs) -> PermissionMatrix` — roles = sorted `auth.role` keys ∪ permission subjects; a cell `[role, uc]` is allowed when the role is in the use case's permission-derived actors; `ui_only` when every granting permission fact of that cell has `layer == "ui"`; no `auth.*` facts → `statement = "No role restriction found in code"` and empty lists.
  - `class Scenario(BaseModel)`: `id: str`, `uc: str`, `kind: Literal["main","exception","boundary","role","state"]`, `title: str`, `given: str`, `expected: str`, `field: str | None = None`, `rows: list[list] = []`, `words: list[str] = []`, `covered_by: list[str] = []`.
  - `build_scenarios(u, ucs, rules, matrix, language: str = "en") -> dict[str, list[Scenario]]` (FA-TST-01, PC-23): order main → one per exception except `permission` → one boundary set per input field having `min`/`max`/`min_length`/`max_length` rules (values from the server-side layer when layers disagree: first of `api, domain, db`, else `ui`; rows `min−1 rejected, min accepted, max accepted, max+1 rejected` for the bounds that exist) → one per role in `matrix.roles` without the use case (only when the use case has permission actors) → one per state of the precondition's state machine outside its `from` values (sorted); query use cases get the main scenario only; ids `TS-<uc id>-<nn>`; at most 30; titles/given/expected from the Task 22 templates (import lazily; until Task 22 exists use plain English strings with the same slots).
  - `scenario_words(s: Scenario, uc, rules) -> set[str]` — main: entity names of postconditions + words of the success message; exception: `ident_words(condition)` + `text_words(outcome)`; boundary: field words; role: role name; state: field + state; all lower-cased, minus `STOPWORDS`, stemmed.
  - `mark_coverage(u, ucs, scenarios) -> None` — tests whose `targets` intersect the use case's reach; each test marks at most one scenario of the use case (FA-TST-02 v1.1): the one with the highest `overlap(test words, scenario words)` when that is ≥ 0.5, ties by higher `jaccard`, then scenario id (test words = `attrs.words` minus `STOPWORDS`, stemmed). A test whose raw `attrs.words` contain one of `reject, fail, throw, invalid, deny, error, not, cannot, without, forbidden, unauthorized` (compared stemmed) is never matched against the `main` scenario.

- [ ] **Step 1: Write the failing tests**

```python
async def test_fixture_matrix_and_scenarios():                          # AC-78, AC-79
    u, ucs, rules = await fixture_model()          # helper in this test file: understanding + rules + use cases
    m = build_matrix(u, ucs)
    assert m.model_dump(include={"roles", "allowed", "ui_only"}) == GOLDEN["permission_matrix"]
    sc = build_scenarios(u, ucs, rules, m)
    mark_coverage(u, ucs, sc)
    assert {k: len(v) for k, v in sc.items()} == GOLDEN["scenario_counts"]
    b = [s for s in sc["UC-ORD-01"] if s.kind == "boundary"]
    assert {s.field: s.rows for s in b} == GOLDEN["boundaries"]["UC-ORD-01"]
    covered = [[s.id, t] for v in sc.values() for s in v for t in s.covered_by]
    assert covered == [[x[0], f"backend/src/test/java/com/acme/order/service/OrderServiceTest.java:{x[1]}"] for x in GOLDEN["covered"]]

def test_ui_only_permission():                                          # AC-78
    # button permission MANAGER (layer ui) on S#approve; endpoint handler without @PreAuthorize
    ...
    assert m.ui_only == [["MANAGER", "UC-ORD-01"]]

def test_no_auth_statement():
    assert build_matrix(u_no_auth, ucs_no_auth).statement == "No role restriction found in code"
```

(`covered_by` holds test fact keys, which are `path:name`.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_matrix.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `fn_matrix.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

