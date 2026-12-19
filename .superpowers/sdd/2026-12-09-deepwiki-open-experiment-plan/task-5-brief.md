### Task 5: Graph — template binding, call resolution, HTTP links, fan-in, entries, reach, components

`difficulty: hard` — several interacting resolution rules.
Checks covered: FA App. A substitutes (calls by unique name, fan-in, BFS depth ≤ 6, components = directories); Review Focus 3.

**Files:**
- Create: `api/services/wiki/understanding/graph.py`
- Test: `tests/backend/understanding/test_und_graph.py`

**Interfaces:**
- Consumes: Task 1 records, `Snapshot`; `ident_words`.
- Produces:
  - `bind_templates(facts: list[Fact], snap: Snapshot) -> None` (PC-7). `ui.screen.attrs.template` is resolved relative to the screen fact's file directory (`./x.html` → `<dir>/x.html`). For facts in that template file: `attrs["screen"] = <screen key>`; `ui.action.key = f"{screen}#{handler}"`; `auth.permission` with `layer=="ui"` and an `object` without `#` → `f"{screen}#{object}"`; same for `ui.enable_condition.attrs.action`; `ui.field.key = f"{screen}.{attrs.name}"`; `ui.text` with `role=="title"` → `attrs["screen"]` set. Facts in the screen's own `.ts` file also get `attrs["screen"]`.
  - `resolve_calls(functions: dict[str, Function]) -> tuple[list[Edge], dict[str, int]]` (PC-5); stats keys `calls_exact, calls_inferred, calls_ambiguous, calls_unknown`; self-calls skipped; edges keep the call line.
  - `norm_http_path(path: str) -> str` (PC-8).
  - `link_http(facts: list[Fact], functions: dict[str, Function]) -> list[Edge]` — one `kind="link"` edge per (consumer fact with `fn`) × (matching provider); provider handler function = function in the provider fact's file whose `qualified == attrs.handler` or whose `name` equals the last segment of `attrs.handler` and whose range contains the fact's end line.
  - `fan_in(edges: list[Edge]) -> dict[str, int]` — distinct callers over `kind=="call"`.
  - `resolve_test_targets(facts: list[Fact], functions: dict[str, Function]) -> None` — sets `attrs["targets"]` (function ids) of each `test.case` from `attrs["calls"]` by PC-5 rule (1) then (3).
  - `resolve_action_handler(fact: Fact, functions) -> str | None` — function in the screen's `.ts` file (same directory, template stem with `.html`→`.ts`) whose name is `attrs.handler`; else the unique function with that name.
  - `find_entries(facts, functions, edges, max_depth: int = 6) -> list[Entry]` (PC-9) — sorted by id; `reach` and `truncated` from `reach()`; `effects` = ids of facts with `fn` in reach and kind in `data.effect, notify.send, messaging.producer`, plus `contract.http.consumes` facts in reach that have no outgoing link edge; `write` per FA §0; `entities[e] = max(weight)` with write 2, read 1. `job` entries: `job.scheduled` facts with `fn` (or `attrs.handler` resolved by unique name); `consumer`: `messaging.consumer` with `fn`.
  - `reach(start: str, edges: list[Edge], max_depth: int = 6) -> tuple[list[str], bool]` — BFS over call and link edges (outgoing edges of a node visited in `(line, dst)` order), start at depth 0; `truncated` = a node at depth `max_depth` has an outgoing edge to an unvisited node.
  - `build_components(snap: Snapshot, functions, facts, fanin: dict[str, int]) -> dict[str, Component]` — from files with kind code/config/i18n, not test, not skipped (PC-6); `unit` = part of the key before the first `/` (or `(root)`); `loc` = Σ lines; `fan_in` = Σ fan-in of functions in its files; `fact_count` = facts in its files.
  - `component_edges(edges, functions, snap) -> dict[tuple[str, str], int]` — call edges between different components, counted.

- [ ] **Step 1: Write the failing tests**

```python
def fn(path, q, start, end, calls=()):
    return Function(id=f"{path}::{q}", name=q.split(".")[-1], qualified=q, path=path, start=start, end=end,
                    calls=[Call(name=n, line=l) for n, l in calls])

def test_resolve_calls_duplicate_names():
    fs = {f.id: f for f in [
        fn("a/A.java", "A.save", 1, 5), fn("b/B.java", "B.save", 1, 5), fn("u/U.java", "U.helper", 1, 3),
        fn("c/C.java", "C.run", 1, 9, [("save", 2), ("bRepo.save", 3), ("B.save", 4), ("helper", 5), ("nothere", 6)]),
        fn("a/A.java", "A.go", 6, 9, [("save", 7)]),
        fn("b/B.java", "B.go", 6, 9, [("this.save", 7)])]}
    fs["c/C.java::C.run"].calls.append(Call(name="b.save", line=8))
    edges, st = resolve_calls(fs)
    got = sorted((e.src.split("::")[1], e.dst.split("::")[1], e.conf) for e in edges)
    assert got == [("A.go", "A.save", "inferred"), ("B.go", "B.save", "exact"),
                   ("C.run", "B.save", "exact"), ("C.run", "B.save", "exact"), ("C.run", "U.helper", "inferred")]
    assert st["calls_ambiguous"] == 2 and st["calls_unknown"] == 1   # "save", "bRepo.save" (method name not unique); "nothere"

def test_link_http():
    # consumer fn F in ui/api.ts with consumes POST "/api/orders/${id}/approve" and GET "${env.api}/api/orders?x=1";
    # provider facts POST /api/orders/{id}/approve handler Ctl.approve, GET /api/orders handler Ctl.list, PUT /api/orders
    ...
    assert sorted((e.dst.split("::")[1], e.conf) for e in links) == [("Ctl.approve", "exact"), ("Ctl.list", "inferred")]
    assert norm_http_path("https://h:8080/api/orders/:id/?q=1") == "/api/orders/{}"

def test_reach_depth_and_truncation():
    chain = [fn("x.py", f"f{i}", i * 10, i * 10 + 5, [(f"f{i+1}", i * 10 + 1)] if i < 8 else []) for i in range(9)]
    fs = {f.id: f for f in chain}
    edges, _ = resolve_calls(fs)
    r, trunc = reach("x.py::f0", edges, 6)
    assert len(r) == 7 and r[0] == "x.py::f0" and trunc

def test_entries_and_effects():
    # action fact (ui.action key "S#go", handler "go") in s.html bound to screen S (s.ts has fn S.go calling Api.go);
    # Api.go has consumes POST /x linked to Ctl.post; Ctl.post calls Svc.do; Svc.do has data.effect update Order
    # and data.effect read Customer; an unlinked provides GET /health with handler Ctl.health; a job.scheduled in Svc.tick
    ...
    assert [e.id for e in entries] == ["endpoint:GET /health", "job:<job key>", "ui_action:S#go"]
    ui = entries[-1]
    assert ui.write and ui.entities == {"Order": 2, "Customer": 1} and ui.screen == "S"

def test_bind_templates_rewrites_keys():
    # ui.screen key OrderDetailComponent template ./order-detail.component.html in ui/src/app/orders/order-detail.component.ts;
    # html facts: ui.action handler approve (key "x#approve"), auth.permission object "approve" layer ui
    ...
    assert action.key == "OrderDetailComponent#approve" and perm.attrs["object"] == "OrderDetailComponent#approve"

def test_test_targets():
    # test.case attrs.calls [["orderService","approve"], ["Map","of"]] with OrderService.approve and OrderController.approve defined
    ...
    assert t.attrs["targets"] == ["backend/.../OrderService.java::OrderService.approve"]

def test_components_exclude_tests_and_docs():
    # snapshot with README.md, a/x.py (10 lines), a/y.py (5 lines), tests/test_x.py
    ...
    assert list(comps) == ["a"] and comps["a"].loc == 15
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_graph.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `graph.py`.** Resolution per PC-5; for rule (1) a class name is `qualified.split(".")[-2]` when `qualified` has a dot.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

