### Task 6: Roll-up summaries with reduce

`difficulty: normal` — GA A2 pseudo-code is complete.
Checks covered: GA "reduce".

**Files:**
- Create: `api/services/wiki/understanding/rollup.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["rollup.component"]`, `ECHO["rollup.repo"]`)
- Test: `tests/backend/understanding/test_und_rollup.py`

**Interfaces:**
- Consumes: `Run`, `tok` (Task 2); `Understanding`, `ComponentSummary`, `RepoSummary`, `FileSummary` (Task 1); `component_edges`, `fan_in` (Task 5).
- Produces:
  - `async def reduce(run: Run, head: str, items: list[str], schema: type[T], *, step: str, level: int = 1) -> T | None` — GA A2: fits `B(summarizer)` → one call; else greedy groups of items with `tok ≤ B − tok(head)` (an item larger than that forms its own group), partial calls in parallel, `level == 4` → `merge_by_code(partials)` else recurse with the partials rendered as items (`model_dump_json()`).
  - `merge_by_code(partials: list[T]) -> T` — first non-empty `purpose`; list fields = ordered union (dedupe by `model_dump_json()` of items); `notes` joined by `" "`.
  - `async def summarize_components(run: Run, u: Understanding) -> dict[str, ComponentSummary]` — per component in parallel; items = one line per file summary `<item path="{path}" fan_in="{n}">{purpose}; symbols: a, b</item>` ordered by file fan-in desc then path; head = `SYSTEM You summarize one component of a repository for a code wiki. Use only the given text. JSON only: purpose, responsibilities, key_files (≤ 10, {path, role}), interfaces ({name, kind, role}), depends_on (component keys), notes.\nUSER <component key="…" files="n" loc="n">` + fact kind counts + top 10 cross-component edges as `a -> b (n)`; drops `key_files` whose path is not an item and `depends_on` not in `u.components`; truncates `key_files` to 10; `sources` = union of children's `sources`, children ranked by (named in `key_files` first, then file fan-in desc, then path), cut to 20; None → `ComponentSummary(key, degraded=True, sources=...)`.
  - `async def summarize_repo(run: Run, u: Understanding, readme_text: str) -> RepoSummary` — one `call_json(step="rollup.repo")`; prompt = `SYSTEM You summarize a repository for a code wiki. Use only the given text. JSON only: purpose, domain, architecture_style, main_flows (≤ 8, {name, components}), notes.\nUSER <build_files>…</build_files><entries>counts by kind</entries><components>` one line per component (`key: purpose; responsibilities`) `</components><readme>` README cut to its first 2000 tokens `</readme>`; build files = paths named `package.json, pom.xml, build.gradle, build.gradle.kts, pyproject.toml, go.mod, Cargo.toml, *.csproj, Dockerfile, docker-compose*.yml`; `main_flows` cut to 8 and component names not in `u.components` dropped; None → `RepoSummary()`.
  - `ECHO["rollup.component"]` → `{"purpose": "Component <key from the <component key=…> tag>", "responsibilities": [], "key_files": [first 3 item paths with role "main"], "interfaces": [], "depends_on": [], "notes": ""}`; `ECHO["rollup.repo"]` → `{"purpose": "Repository summary", "domain": "", "architecture_style": "layered", "main_flows": [], "notes": ""}`.

- [ ] **Step 1: Write the failing tests**

```python
async def test_reduce_single_call_when_fits():
    run = Run.create(FakeLLM({"rollup.component": '{"key": "c", "purpose": "P"}'}))
    out = await reduce(run, "head", ["a", "b"], ComponentSummary, step="rollup.component")
    assert out.purpose == "P" and len(run.meter.records) == 1

async def test_reduce_splits_and_merges():
    s = Settings().with_budget("summarizer", 300)
    answers = iter([f'{{"key": "c", "purpose": "P{i}", "responsibilities": ["r{i}"]}}' for i in range(100)])
    run = Run.create(FakeLLM({"rollup.component": lambda p: next(answers)}), s)
    items = [("word " * 60).strip() for _ in range(10)]      # ~60 tokens each
    out = await reduce(run, "head", items, ComponentSummary, step="rollup.component")
    assert len(run.meter.records) > 1 and out.purpose.startswith("P")

async def test_reduce_stops_at_level_4():
    s = Settings().with_budget("summarizer", 300)
    run = Run.create(FakeLLM({"rollup.component": '{"key": "c", "purpose": "' + "x " * 200 + '", "responsibilities": ["r"]}'}), s)
    out = await reduce(run, "h", ["y " * 200] * 3, ComponentSummary, step="rollup.component")
    assert out is not None and out.responsibilities == ["r"]   # merged by code, no infinite recursion

async def test_component_summary_drops_unknown_entries():
    # u with component "a" (files a/x.py, a/y.py) and "b"; answer key_files [a/x.py, zzz.py], depends_on [b, nope]
    ...
    assert [k.path for k in cs.key_files] == ["a/x.py"] and cs.depends_on == ["b"] and len(cs.sources) <= 20

async def test_component_summary_degraded():
    run = Run.create(FakeLLM({"rollup.component": "bad", "rollup.component.repair": "bad"}))
    ...
    assert out["a"].degraded

async def test_repo_summary_readme_toggle():
    fake = FakeLLM({"rollup.repo": '{"purpose": "R", "main_flows": [{"name": "f", "components": ["a", "zz"]}]}'})
    run = Run.create(fake)
    rs = await summarize_repo(run, u, "# Title\nREADME BODY")
    assert rs.main_flows[0].components == ["a"] and "README BODY" in fake.calls[-1][1]
    await summarize_repo(run, u, "")
    assert "README BODY" not in fake.calls[-1][1]
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_rollup.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `rollup.py` and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

