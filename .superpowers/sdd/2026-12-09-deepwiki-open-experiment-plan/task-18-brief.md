### Task 18: Engine v2, request/cache schema fields, task dispatch

`difficulty: hard` — touches deepwiki-open's task flow and cache format.
Checks covered: GA App. A scope ("engine flag, results in the existing cache JSON, frontend unchanged"); G1, G4 on the fixture; Review Focus 8.

**Files:**
- Modify: `api/schemas/repo.py` (fields + enum value), `api/schemas/wiki.py` (optional cache fields), `api/services/wiki/tasks.py` (dispatch block at the top of `generate_repo_wiki` only)
- Create: `api/services/wiki/understanding/engine_v2.py`, `api/services/wiki/understanding/run.py`
- Test: `tests/backend/understanding/test_und_engine_v2.py`, `tests/backend/understanding/test_und_run.py`

**Interfaces:**
- Consumes: Tasks 1–17; `api.repository.Repo(repo_url, type, access_token=)` (`.is_local`, `.downloaded`, `.download()`, `.save_path`); `api.services.wiki.structure.detect_default_branch(path)`; `api.services.wiki.content.RepoUrlContext(type, repo_url, default_branch)`, `post_process_wiki_content(content, file_paths, ctx)`; `api.services.wiki.save_wiki_cache(owner=, repo=, repo_type=, language=, wiki_cache=)`; `WikiPage`, `WikiSection`, `WikiStructureModel`, `WikiCacheData`, `RepoInfo`.
- Produces (schema edits, additive only):
  - `api/schemas/repo.py` `WikiTaskRequest`: `engine: Literal["v1", "v2"] = Field("v1", description="Generation engine")`, `wiki_type: Literal["comprehensive", "concise", "functional"] | None = Field(None, description="Wiki type; overrides comprehensive when set")`, property `depth -> str` = `wiki_type` if it is `comprehensive`/`concise`, else `"comprehensive" if self.comprehensive else "concise"`. `repo_key` unchanged.
  - `TaskStatus.UNDERSTANDING = "understanding"` (inserted after `INDEXING`; `is_terminal` unchanged).
  - `api/schemas/wiki.py` `WikiCacheData`: `engine: str | None = None`, `wiki_type: str | None = None`, `brief: dict | None = None`, `functional_model: dict | None = None`, `run_report: dict | None = None`.
  - `api/services/wiki/tasks.py`, first lines inside `generate_repo_wiki` before `try:`:
    ```python
    if task.request.engine == "v2" or task.request.wiki_type == "functional":
        from api.services.wiki.understanding.run import run_understanding_task
        await run_understanding_task(task)
        return
    ```
- Produces (`engine_v2.py`):
  - `@dataclass class EngineResult: structure: WikiStructureModel; pages: dict[str, WikiPage]; report: dict; understanding: Understanding`.
  - `index_content(page: Slot, pages: list[Slot]) -> str` — `"## Purpose and Scope\n\n" + "\n".join(f"- [{p.title}]({p.key}): {p.purpose}" for p in children by number)`.
  - `to_structure(pages: list[Slot], u, depth, repo_name) -> WikiStructureModel` — `id="wiki"`, `title=repo_name`, `description=u.repo_summary.purpose or ""`, `pages` = `WikiPage(id=key, title, content="", filePaths=files, importance, relatedPages=related)` in number order; comprehensive: `sections` = one `WikiSection(id=f"section-{i}", title=section, pages=[keys])` per section in `SECTIONS` order (index page first), `rootSections` = all section ids; concise: `sections=None`, `rootSections=None`.
  - `async def generate_v2(run: Run, root: str, *, depth: str, repo_name: str, url_ctx: RepoUrlContext, filters: dict | None = None, readme: bool = True, on_page: Callable[[str], None] | None = None) -> EngineResult` — `understand` → `build_frame` → `plan_wiki` → for each non-index page in parallel: `assemble` (fixed tokens = `tok(SYSTEM_PAGE + page plan + outline)`) → `write_page` → `insert(md, render_parts(page.generated), assigned)` (assigned = the outline section listing that id) → `validate_page` (with `write_missing` = `write_section`) → `post_process_wiki_content(md, page.files, url_ctx)`; failed page or `empty_output` → content `f"Error generating content: {reason}"` (same placeholder as v1) with reason `validation_failed` / `empty_output`; index pages by `index_content`; `on_page(key)` after each page. `report` = `{"engine": "v2", "depth", "pages": n, "failed": [...], "issues": {key: [...]}, "citations_raw": Σ counts_raw, "citations_final": Σ counts_final, "modes": {"page": n, "section": n}, "meter": run.meter.summary(), "totals": run.meter.totals(), "stats": u.stats}`.
- Produces (`run.py`):
  - `async def run_understanding_task(task: WikiTask, *, llm: LLM | None = None, settings: Settings | None = None) -> None` — mirrors `generate_repo_wiki`: `Repo(...)`; download when remote and not downloaded (no RAG index is built); `task.default_branch = detect_default_branch(save_path)`; status `UNDERSTANDING`; `run = Run.create(llm or GeneratorLLM(r.provider, r.model), settings or Settings.from_env() with language=r.language)`; v2 → `generate_v2(...)` with status `DETERMINING_STRUCTURE` before planning (set through a callback after `understand`), `task.wiki_structure` set before writing, status `GENERATING`, `task.pages_done += 1` per page; functional → Task 23 fills this branch (until then raise `NotImplementedError("functional")`); save with `save_wiki_cache(...)` exactly like `tasks._save` (token `None`) plus `engine`, `wiki_type` (`r.wiki_type or r.depth`), `brief=u.brief.model_dump()`, `run_report=report`; status `COMPLETED`; any exception → `FAILED`, `task.error = str(e)` (never the token).

- [ ] **Step 1: Write the failing tests**

```python
# test_und_engine_v2.py
async def test_v2_on_fixture_concise_and_comprehensive():                 # G1, G4
    for depth, n_comp in (("concise", 4), ("comprehensive", 8)):
        run = Run.create(fixture_fake(), Settings(language="vi", min_chars=100))
        res = await generate_v2(run, FIXTURE_ROOT, depth=depth, repo_name="order_app",
                                url_ctx=RepoUrlContext(type="local", repo_url=FIXTURE_ROOT, default_branch="main"))
        comp = [p for p in res.structure.pages if p.id.startswith("component--")]
        assert len(comp) == n_comp == GOLDEN["frame"][f"{depth}_component_pages"]
        assert (res.structure.sections is None) == (depth == "concise")
        arch = res.pages["architecture"].content
        assert "graph TD" in arch and "| POST | /api/orders/{id}/approve | OrderController.approve |" in arch
        assert not res.report["failed"] and res.report["citations_final"]["valid"] > 0
        assert set(res.pages) == {p.id for p in res.structure.pages}

async def test_v2_without_readme():                                       # G1
    res = await generate_v2(..., readme=False)
    assert {"overview", "architecture"} <= set(res.pages)

async def test_failed_page_placeholder():
    run = Run.create(fixture_fake(**{"write.page": "", "write.section": "", "write.purpose": ""}), Settings(min_chars=100))
    res = await generate_v2(run, FIXTURE_ROOT, depth="concise", ...)
    assert res.pages["overview"].content.startswith("Error generating content:") and "overview" in res.report["failed"]

# test_und_run.py
def test_request_defaults_unchanged():
    r = WikiTaskRequest(repo_url="x", type="local", owner="o", repo="r")
    assert (r.engine, r.wiki_type, r.depth, r.repo_key) == ("v1", None, "comprehensive", "local_o_r")
    assert WikiTaskRequest(repo_url="x", type="local", owner="o", repo="r", comprehensive=True, wiki_type="concise").depth == "concise"
    assert TaskStatus("understanding") is TaskStatus.UNDERSTANDING and not TaskStatus.UNDERSTANDING.is_terminal()

def test_cache_backward_compatible():
    old = {"wiki_structure": {"id": "w", "title": "t", "description": "d", "pages": []}, "generated_pages": {}}
    c = WikiCacheData.model_validate(old)
    assert c.engine is None and c.brief is None

async def test_dispatch_v1_untouched(monkeypatch):
    called = {}
    monkeypatch.setattr("api.services.wiki.understanding.run.run_understanding_task", lambda t: called.setdefault("x", 1))
    # v1 request: generate_repo_wiki must not call run_understanding_task (patch Repo/repo_index_exist/_determine_structure to raise a marker)
    ...
    assert "x" not in called

async def test_run_task_saves_cache(monkeypatch, tmp_path):
    saved = {}
    async def fake_save(**kw): saved.update(kw)
    monkeypatch.setattr("api.services.wiki.understanding.run.save_wiki_cache", fake_save)
    task = WikiTask.from_wiki_request(WikiTaskRequest(repo_url=FIXTURE_ROOT, type="local", owner="acme", repo="order_app",
                                                      engine="v2", comprehensive=False, language="vi"))
    await run_understanding_task(task, llm=fixture_fake(), settings=Settings(language="vi", min_chars=100))
    assert task.status == TaskStatus.COMPLETED and task.pages_done == len(task.wiki_structure.pages)
    c = saved["wiki_cache"]
    assert c.engine == "v2" and c.wiki_type == "concise" and c.repo.token is None and c.brief["capabilities"]
    assert c.run_report["totals"]["calls"] > 0
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_engine_v2.py tests/backend/understanding/test_und_run.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement** the schema fields, the dispatch block, `engine_v2.py` and `run.py`. Do not change anything else in `tasks.py`.
- [ ] **Step 4: Run to verify pass**, then run the **regression** command (existing wiki tests must still pass).
- [ ] **Step 5: Run the full new suite.**

---

# Stage 3 — Functional wiki

