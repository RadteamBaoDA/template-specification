### Task 8: System Brief skeleton (FA §3.2)

`difficulty: hard` — FA-BRF-03 grouping has seven ordered rules.
Checks covered: FA-BRF-01..07; AC-83 (capability id stable under entry rename); Review Focus 7.

**Files:**
- Modify: `api/services/wiki/understanding/model.py` (add Brief records; change `Understanding.brief` to `Brief | None`)
- Create: `api/services/wiki/understanding/brief.py`
- Test: `tests/backend/understanding/test_und_brief.py`

**Interfaces:**
- Consumes: `Understanding`, `Entry`, `Fact`, `Label` (Task 1); `compute_labels` output in `u.labels` (Task 7); `jaccard`, `text_words`, `norm_name`.
- Produces (`model.py`, FA §3.1; `evidence` = fact ids or labels; `Confidence = Literal["confirmed","inferred","unknown"]`):
  - `TextItem{text: str = "", confidence: Confidence = "unknown", evidence: list[str]}`
  - `Actor{id, name, kind: Literal["human","system","timer","device"], roles: list[str], confidence, evidence}`
  - `Capability{id, code, name: str = "", description: str = "", actors: list[str], entries: list[str], screens: list[str], entities: list[str], key_flows: list[str], confidence, evidence, primary_entity: str | None = None, route_prefix: str | None = None}`
  - `BriefEntity{id, name, business_name: str = "", description: str = "", states: list[str], confidence, evidence}`
  - `ExternalSystem{id, name, kind: Literal["http","db","queue","file","mail","other"], direction: Literal["in","out","both"], contracts: list[str], confidence, evidence}`
  - `GlossaryEntry{term, meaning, source, confidence}`
  - `Unknown{id, kind, subject, question: str = "", impact: int = 0, status: Literal["open","resolved","report_only"], answer: str | None = None, evidence: list[str]}`
  - `Brief{purpose: TextItem, domain: TextItem, actors: list[Actor], capabilities: list[Capability], entities: list[BriefEntity], external_systems: list[ExternalSystem], deployment_units: list[str], stack: list[str], glossary: list[GlossaryEntry], unknowns: list[Unknown], stats: dict[str, int], digest: str = ""}`
- Produces (`brief.py`):
  - `capability_code(name: str, taken: set[str]) -> str` (PC-11); `capability_id(basis: str) -> str` (PC-11).
  - `status_field(entity: Fact) -> str | None` — first field whose type is a `data.enum` key or whose name matches `(?i)status|state|stage|phase`.
  - `build_skeleton(u: Understanding) -> Brief` — fills `actors` (FA-BRF-01; ids `actor-<lower name>`; "External client" = system actor when any `endpoint` entry exists; "User" only when screens exist and no `auth.role`), `capabilities` (FA-BRF-03 rules 1–7 below; `name` = top thing label of the primary entity or the entity name, `confidence="unknown"` until Task 9), `entities` (FA-BRF-04, ordered by number of entries touching them desc, then name; `states` = enum values of `status_field` ∪ transition `from`/`to` values, sorted), `external_systems` (FA-BRF-05: unlinked `contract.http.consumes` grouped by host (`urlparse` netloc) or by the `${…}` placeholder name, kind `http`, direction `out`; `notify.send` per channel → name = channel, kind `mail` for email else `other`; `messaging.*` → kind `queue`, name `attrs.broker` or topic; `config.value` whose name matches `(?i)datasource|database|db\.url|database_url` → kind `db`), `key_flows` (FA-BRF-06, PC-12, ≤ 3 entry ids), `deployment_units` (directories of build files, see Task 6), `stack` (sorted language names from file suffixes: `.py` Python, `.ts/.tsx` TypeScript, `.js/.jsx` JavaScript, `.java` Java, `.kt` Kotlin, `.cs` C#, `.go` Go, `.sql` SQL, `.html` HTML). Items without evidence are not stored (evidence: capability → its entry fact ids; actor → role fact ids, or entry fact ids; entity → entity fact id; external system → its fact ids).
  - Capability rules (FA-BRF-03), in order:
    1. primary entity of an entry = max weight in `entry.entities`; ties → largest word overlap between the entity's labels and the entry's top label; then alphabetical.
    2. entries without entity → primary entity of the majority of entries on the same screen; else group key `route:<first two path segments>` from the entry fact's path (endpoint/consumes) — e.g. `/api/reports/daily` → `/api/reports`; else `component:<component of the handler>`.
    3. entities related by `relations[].kind == "composition"` (or an owning foreign key in `relations`) merge into the owner's group (owner = entity that declares the relation).
    4. a group with one entry merges into the group with the highest `0.5·J(entities) + 0.3·J(label words) + 0.2·J(components of reach)` when ≥ 0.3, else into group "Other" (`code="OTH"`).
    5. a group with more than 12 write entries is split by screen (entries without screen stay together).
    6. more than 25 groups → repeatedly merge the smallest group into its most similar group until 25.
    7. `id` by PC-11 from the primary entity (or route/component basis); codes assigned in order of descending entry count, then id.

- [ ] **Step 1: Write the failing tests** (build `Understanding` objects directly; helper `mk_u(entries=..., facts=..., labels=...)`).

```python
def test_actors_backend_only():
    # facts: auth.role ADMIN; job.scheduled; one endpoint entry, no ui.screen
    b = build_skeleton(u)
    assert [(a.name, a.kind) for a in b.actors] == [("ADMIN", "human"), ("External client", "system"), ("Timer", "timer")]

def test_actors_user_when_screens_and_no_roles():
    ...
    assert [a.name for a in b.actors] == ["User"]

def test_capability_grouping():
    # e1 ui_action writes Order(2) reads Customer(1) on screen S1; e2 reads Order on S2; e3 no entity on S1;
    # e4 endpoint /api/reports/daily no entity; e5 writes OrderItem (Order declares composition OrderItem)
    b = build_skeleton(u)
    groups = {c.code: sorted(c.entries) for c in b.capabilities}
    assert groups == {"ORD": ["e1", "e2", "e3", "e5"], "OTH": ["e4"]}     # e4 single → similarity < 0.3 → Other

def test_split_and_merge_limits():
    # 14 write entries on Order, 7 on screen A and 7 on screen B → two capabilities (ORD, ORDE)
    ...
    assert sorted(c.code for c in b.capabilities) == ["ORD", "ORDE"]

def test_codes_and_ids_stable():
    assert capability_code("Order", set()) == "ORD" and capability_code("Ordinal", {"ORD"}) == "ORDI"
    assert capability_code("Or", set()) == "ORX"
    b1 = build_skeleton(u); u2 = rename_handler(u, "S.approve", "S.approveOrder")   # helper in the test
    assert [c.id for c in build_skeleton(u2).capabilities] == [c.id for c in b1.capabilities]   # AC-83 part

def test_entities_external_flows():
    # Order (status: OrderStatus enum PENDING/APPROVED/CANCELLED) touched by 2 entries, Customer by 1;
    # consumes POST "${payment.url}/charge" unlinked; notify.send email
    ...
    assert [e.name for e in b.entities] == ["Order", "Customer"]
    assert b.entities[0].states == ["APPROVED", "CANCELLED", "PENDING"]
    assert sorted((x.name, x.kind) for x in b.external_systems) == [("email", "mail"), ("payment.url", "http")]
    assert len(b.capabilities[0].key_flows) <= 3
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_brief.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement the records and `brief.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

