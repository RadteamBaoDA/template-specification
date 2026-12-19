### Task 15: Code-generated parts (A8: component diagram, endpoint table, insert)

`difficulty: normal` — fully specified output formats.
Checks covered: AC-14 (generated parts byte-identical for the same input); GA App. A A8 scope.

**Files:**
- Create: `api/services/wiki/understanding/generated.py`
- Test: `tests/backend/understanding/test_und_generated.py`

**Interfaces:**
- Consumes: `Understanding`, `component_edges` (Task 5), `label`.
- Produces:
  - `component_diagram(u: Understanding, snap: Snapshot) -> str` — Mermaid:
    ```
    graph TD
      subgraph u0["backend"]
        c0["backend/api"]
        …
      end
      c0 -->|3| c2
    ```
    Units sorted; node ids `c<i>` by sorted component key; more than 30 components → one node per unit instead (`n<i>["<unit>"]`, no subgraphs, edges aggregated per unit pair, self-edges dropped); edges from `component_edges` (both `exact` and `inferred`), label = count, keep the 60 largest by `(−count, src, dst)`, print sorted by `(src id, dst id)`; result wrapped in ```` ```mermaid ```` fences.
  - `endpoint_table(u: Understanding, files: set[str] | None = None) -> str` — `| Method | Path | Handler | Source |` + `|---|---|---|---|` + one row per `contract.http.provides` fact sorted by key (restricted to `files` when given): `| GET | /api/orders | OrderController.list | [path:a-b]() |`; no endpoints → `""`.
  - `GENERATED_DESC = {"component_diagram": "diagram of components and the calls between them", "table:http_endpoints": "table of HTTP endpoints with handlers"}`.
  - `render_parts(ids: list[str], u, snap) -> dict[str, str]` — empty parts left out.
  - `insert(md: str, parts: dict[str, str], assigned: dict[str, str]) -> str` — for each id in sorted order: `<!-- gen:id -->` present → replaced; else appended at the end of the H2 section whose title equals `assigned[id]` (case-insensitive), else at the end of the first H2 section, else at the end; then every remaining `<!-- gen:… -->` marker is removed. Parts are separated by one blank line.

- [ ] **Step 1: Write the failing tests**

```python
def test_component_diagram_exact():
    # u with components backend/api, backend/service, ui/app; edges api→service ×2 (call), ui/app→backend/api ×1 (link only → ignored)
    assert component_diagram(u, snap) == (
        "```mermaid\ngraph TD\n"
        '  subgraph u0["backend"]\n    c0["backend/api"]\n    c1["backend/service"]\n  end\n'
        '  subgraph u1["ui"]\n    c2["ui/app"]\n  end\n'
        "  c0 -->|2| c1\n```")

def test_component_diagram_is_deterministic():                        # AC-14
    assert component_diagram(u, snap) == component_diagram(shuffled(u), snap)

def test_grouping_over_30_and_edge_cap():
    # 40 components in 4 units, 100 distinct inter-component edges
    d = component_diagram(big_u, snap)
    assert "subgraph" not in d and d.count('["') == 4 and d.count("-->") <= 60

def test_endpoint_table():
    assert endpoint_table(fixture_like_u).splitlines()[2] == \
        "| GET | /api/orders | OrderController.list | [backend/src/main/java/com/acme/order/api/OrderController.java:19-20]() |"

def test_insert():
    md = "## Purpose and Scope\n\nA.\n\n## Components\n\nB.\n<!-- gen:component_diagram -->\n\n## Endpoints\n\nC.\n<!-- gen:unknown -->\n"
    out = insert(md, {"component_diagram": "D1", "table:http_endpoints": "T1"}, {"table:http_endpoints": "Endpoints"})
    assert "B.\nD1" in out and out.rstrip().endswith("C.\n\nT1") and "gen:" not in out
    assert insert("## A\n\nx\n\n## B\n\ny\n", {"p": "P"}, {}) == "## A\n\nx\n\nP\n\n## B\n\ny\n"
```

(19–20 = the `@GetMapping` line and the handler line found by the Spring parser in the fixture controller.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_generated.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `generated.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

