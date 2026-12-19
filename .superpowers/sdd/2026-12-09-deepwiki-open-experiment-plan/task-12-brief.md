### Task 12: Frame of slots and budget (A3, A4)

`difficulty: normal` — GA A3/A4 pseudo-code plus fixed tables.
Checks covered: GA App. A "frame and budget for the worked example in §12 (both depths)"; G1, G4 inputs.

**Files:**
- Create: `api/services/wiki/understanding/frame.py`
- Test: `tests/backend/understanding/test_und_frame.py`

**Interfaces:**
- Consumes: `Understanding`, `Component`, `Fact` (Task 1); `u.functions`, `u.files`.
- Produces:
  - `@dataclass class OutlineSection: title: str; purpose: str; uses: tuple[str, ...] = (); generated: tuple[str, ...] = ()`.
  - `@dataclass class Slot: key: str; doc_type: str; section: str; title: str; required: bool; scope: str | None; unit: str; outline: list[OutlineSection]; cand_files: list[str]; cand_symbols: list[str]; facts: list[str]; generated: list[str]; purpose: str = ""; importance: str = "medium"; aliases: list[str] = field(default_factory=list); related: list[str] = field(default_factory=list); files: list[str] = field(default_factory=list); symbols: list[str] = field(default_factory=list); number: int = 0; issues: list[str] = field(default_factory=list); topic_keywords: list[str] = field(default_factory=list)`. (The planner turns slots into pages by filling the trailing fields; there is no separate Page class.)
  - `SECTIONS = ["Overview", "Architecture", "Components", "Flows", "Topics", "Operations", "Reference"]`.
  - `slot_key(*parts: str) -> str` — `"--".join(re.sub(r"[^A-Za-z0-9_-]+", "-", p).strip("-") for p in parts)` (PC-17).
  - `OUTLINES: dict[tuple[str, str], list[OutlineSection]]` keyed `(doc_type, depth)`; required H2 = these titles; each list ≤ 4 sections for concise, ≤ 6 for comprehensive:

| doc_type | concise sections (title — uses / generated) | comprehensive adds |
|---|---|---|
| overview | Purpose and Scope — `doc.existing`; Repository Layout; Build, Run and Configuration — `config.value`; Main Flows — `ui.action, contract.http.provides, job.scheduled, messaging.consumer` | Technology Stack; Where to Start |
| architecture | Purpose and Scope; Components — gen `component_diagram`; Dependencies — `contract.http.consumes, messaging.producer, messaging.consumer`; Endpoints — `contract.http.provides`, gen `table:http_endpoints` | Data and Persistence — `data.entity, data.effect, data.table`; Cross-cutting Concerns — `auth.role, auth.permission, auth.filter, config.value` |
| key_flows | Purpose and Scope; Entry Points — `ui.action, contract.http.provides, job.scheduled, messaging.consumer`; Main Flows — `data.effect, notify.send, messaging.producer`; Error Handling — `rule.guard, ui.message` | State Changes — `rule.state_transition, rule.calculation` |
| configuration (comprehensive only) | — | Purpose and Scope; Configuration Values — `config.value`; Build and Deployment; Environments |
| component | Purpose and Scope; Responsibilities; Key Files and Symbols; Interfaces and Dependencies — `contract.http.provides, contract.http.consumes, messaging.producer, messaging.consumer` | Data and State — `data.entity, data.effect, rule.state_transition`; Error Handling — `rule.guard, rule.validation` |
| other | same as component concise | — |
| topic | Purpose and Scope; Details; Related Code | — |

    Purposes are one short sentence each (e.g. "Endpoints: the HTTP endpoints this repository provides, grouped by resource."); write them in the module. `glossary` has no outline (budget-only, PC-15).
  - `CORE: dict[str, list[str]]` = `concise: [overview, architecture, key_flows, glossary]`, `comprehensive: [overview, architecture, key_flows, configuration, glossary]`; `key_flows` is dropped from the core when `u.entries` is empty.
  - `SECTION_OF = {overview: Overview, architecture: Architecture, key_flows: Flows, configuration: Operations, glossary: Reference, component: Components, other: Components, topic: Topics}`.
  - `TITLES = {"en": {overview: "Overview", architecture: "Architecture", key_flows: "Key Flows", configuration: "Configuration and Deployment", other: "Other components in {unit}"}, "vi": {overview: "Tổng quan", architecture: "Kiến trúc", key_flows: "Luồng chính", configuration: "Cấu hình và triển khai", other: "Các thành phần khác trong {unit}"}}` (component pages: the component key).
  - `rank_components(u: Understanding) -> list[str]` — `n(x) = (x − min)/(max − min)` (0 when max = min); `s = 0.5·n(loc) + 0.3·n(fan_in) + 0.2·n(fact_count)`; order by `s` desc, then key.
  - `budget(depth: str, n_components: int) -> int` — concise `max(6, min(12, n))`, comprehensive `max(15, min(60, 2n))`.
  - `build_frame(u: Understanding, depth: str) -> list[Slot]`:
    1. core slots (keys = doc_type, scope None, unit `""`, required True);
    2. `k = max(1, budget − len(core))`; first `k` ranked components → `component` slots (`slot_key("component", key)`, scope = component key, unit = `Component.unit`);
    3. rest: comprehensive → one `other` slot per `(unit, parent)` where `parent` = component key without its last `/` segment (`slot_key("other", unit, parent)`), scope = comma-joined component keys; concise → only rows of the architecture table (stored on the architecture slot as `facts` of nothing; the endpoint table and component diagram already list them);
    4. `cand_files`: repo-scope slots → all non-test code/config files; component/other → their files; ranked by (carries a slot fact first, then Σ fan-in of its functions desc, then LOC desc, then path), cut to 40; `cand_symbols`: functions in `cand_files` that carry a slot fact first, then fan-in desc, then id, cut to 60; `facts` = ids of facts in scope whose kind is in the union of the outline's `uses`; `generated` = union of the outline's generated ids;
    5. finally remove the `glossary` slot (PC-15) and return slots in (section order, required first, rank) order.

- [ ] **Step 1: Write the failing tests**

```python
def worked_example_u():
    # components api (12 files, loc 1200, fan_in 30, facts 8), domain (20 files, loc 2400, fan_in 40, facts 4),
    # infra (9 files, loc 600, fan_in 5, facts 1); one ui_action entry → key_flows present
    ...

def test_ranking_and_budget():
    u = worked_example_u()
    assert rank_components(u) == ["domain", "api", "infra"]
    assert (budget("concise", 3), budget("comprehensive", 3)) == (6, 15)
    assert (budget("concise", 30), budget("comprehensive", 40)) == (12, 60)

def test_worked_example_concise():                       # GA §12
    keys = [s.key for s in build_frame(worked_example_u(), "concise")]
    assert keys == ["overview", "architecture", "component--domain", "component--api", "key_flows"]

def test_worked_example_comprehensive():
    keys = [s.key for s in build_frame(worked_example_u(), "comprehensive")]
    assert keys == ["overview", "architecture", "component--domain", "component--api", "component--infra",
                    "key_flows", "configuration"]

def test_other_components_grouping():
    # 70 components backend/c00 … backend/c69 (unit "backend"), LOC 1000 − i → budget 60, core 5, k = 55
    slots = build_frame(u70, "comprehensive")
    assert len([s for s in slots if s.doc_type == "component"]) == 55
    other = [s for s in slots if s.doc_type == "other"]
    assert [s.key for s in other] == ["other--backend--backend"] and len(other[0].scope.split(",")) == 15

def test_outline_limits():
    for (doc, depth), secs in OUTLINES.items():
        assert len(secs) <= (4 if depth == "concise" else 6) and secs[0].title == "Purpose and Scope"

def test_no_entries_drops_key_flows():
    ...
    assert "key_flows" not in [s.key for s in build_frame(u_without_entries, "concise")]

def test_cand_lists_capped():
    # one component with 70 files and 100 functions
    ...
    assert len(s.cand_files) == 40 and len(s.cand_symbols) == 60
```

(`worked_example_u` builds `Understanding` with `components` and `files` only; a file per component of LOC `loc/files`; `u.entries = [Entry(...)]`.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_frame.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `frame.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

