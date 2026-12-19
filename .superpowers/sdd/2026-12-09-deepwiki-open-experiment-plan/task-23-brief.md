### Task 23: Functional pages, leak check, functional engine and task wiring (FA §5 at App. A scope)

`difficulty: hard` — page assembly, evidence rule, leak repair and task wiring.
Checks covered: AC-80; FA App. A "pages of documents 1, 3, 4, 6, 7, 9, 11 without RAG", "no page sentence without evidence"; H1–H3 inputs.

**Files:**
- Create: `api/services/wiki/understanding/fn_pages.py`, `api/services/wiki/understanding/engine_functional.py`
- Modify: `api/services/wiki/understanding/run.py` (functional branch), `api/services/wiki/understanding/fake.py` (add `ECHO["fn.page"]`)
- Test: `tests/backend/understanding/test_und_fn_pages.py`, `tests/backend/understanding/test_und_engine_functional.py`

**Interfaces:**
- Consumes: Tasks 1–22; `EngineResult`, `RepoUrlContext`, `post_process_wiki_content`; `validate.parse_citations`/`check` (Task 17).
- Produces (`fn_pages.py`):
  - `FN_SECTIONS = ["System", "Features", "Use Cases", "Business Rules", "Lifecycles", "Test Scenarios", "Open Questions"]`.
  - Page keys (FA-PRF-02): `fn-overview`, `fn-feature--<cap id>`, `fn-uc--<uc id>`, `fn-rules--<cap id>`, `fn-lifecycle--<entity>`, `fn-tests--<cap id>`, `fn-open-questions`.
  - `@dataclass class FnPage: key: str; title: str; section: str; md: str; files: list[str]; importance: str; issues: list[str]`.
  - Notes (coverage, confidence) are written as `> ` blockquotes; Summary, Preconditions, Postconditions, Business Rules and actor lists are `- ` lists; every step, exception, list item and table row built by code carries the citations of its facts.
  - Evidence rule (PC-30): the LLM parts (overview narrative, feature description, one paragraph per lifecycle state) get numbered records `[E1] …` and must end every sentence with refs; code maps each ref to the record's evidence labels and writes them as `[path:a-b]()`; sentences without a valid ref are removed and counted (`removed_sentences`). Code-built rows, steps and statements carry the labels of their facts.
  - `LLM_PAGE_PROMPT = "SYSTEM You write {what} for business readers in {language}. Use only the numbered records. End every sentence with at least one reference like [E1]. No code identifiers, file paths or framework names.\nUSER <digest>{digest}</digest>\n<records>\n{records}\n</records>"`; one `run.call(step="fn.page")` per LLM part.
  - Builders (each returns `FnPage`; outlines from FA-PRF-04; "screen" becomes "interface" when the repo has no `ui.screen`, FA-PRF-07):
    - `overview_page(...)` — "## Purpose and Scope" (LLM narrative from digest + capability records), "## Features" (table capability → description, linked to its feature page), "## Roles and Permissions" (PC-24: matrix table roles × use cases, `allowed` / `UI only`, or the FA-PRM-02 statement), "## Traceability".
    - `feature_page(cap, ...)` — What it is for (LLM) · Who uses it (actors) · Use Cases (table: id, title, actors; query use cases always here; concise: each command use case as an H3 section with the use case body) · Screens (table: screen label, route) · Data (entities with business names) · Rules (link to the catalogue) · Open Questions (when any) · Traceability.
    - `use_case_page(uc, phrase, ...)` — comprehensive only (≤ `settings.max_use_case_pages`, the rest stay sections of their feature page): Summary (id, goal, actors, trigger, confidence; a confidence note on top when inferred) · Preconditions · Main Flow (numbered steps with the locked sentences) · Alternative and Exception Flows · Postconditions · Business Rules (ids + statements) · Screens · Test Scenarios (links to `fn-tests--<cap id>`) · Open Questions (when any) · Traceability (table `item → code location` with citations; identifiers allowed only here).
    - `rules_page(cap, rules)` — table `| Id | Statement | Class | Enforced at | Flag |` (`Inconsistency` flag) + Traceability.
    - `lifecycle_page(sm, ...)` — Purpose and Scope · States (LLM paragraph per state) · Diagram (`render_state_diagram`) · No transition found in code (when `no_incoming`) · Traceability.
    - `tests_page(cap, scenarios)` — note "Coverage is estimated from test names." + one table per use case `| Id | Scenario | Expected | Coverage |` (coverage `likely covered by <test name>` / `no matching test found`) + boundary tables.
    - `open_questions_page(unknowns)` — table `| Id | Kind | Subject | Question | Status |` for Brief and functional unknowns.
  - `find_leaks(md: str, u, snap) -> list[str]` (FA-PRF-06): outside the `## Traceability` section and outside code spans, in order of appearance, tokens matching `[A-Za-z_][\w.]*[\w]` that are written as identifiers (contain `_`, `.`, or a lower-to-upper case change) and whose `ident_words` equal the `ident_words` (≥ 2 words) of a function name, a function `qualified` name, a class name or a `data.entity` name; plus any token equal to a snapshot path.
  - `async fix_leaks(run, page: FnPage, u, snap) -> FnPage` — sentences with leaks → one `step="repair"` call for their section ("Rewrite without code identifiers: …"); leaks still present → each token replaced by its top business label (`top_business_label(u.labels[id])`, else the identifier words joined by spaces); Traceability unchanged.
  - `render_citations(md: str, url_ctx) -> str` — after validation, `[path:a-b]()` in functional pages becomes `[evidence](<generate_file_url(...)>)` (PC-24).
- Produces (`engine_functional.py`):
  - `async def generate_functional(run, root, *, depth, repo_name, url_ctx, filters=None, readme=True, on_stage=None, on_page=None) -> EngineResult` — `understand` → `merge_rules` → `build_use_cases` → `build_state_machines` + `label_transitions` → `build_matrix` → `build_scenarios` + `mark_coverage` → `phrase_rules` → `phrase_use_case` per command use case (parallel) → pages → `fix_leaks` → citation check (invalid citations removed with `validate.check` against the snapshot and the page's evidence labels) → `render_citations` → `WikiPage`s; structure always has sections (`FN_SECTIONS` order, `section-<i>`), pages numbered in section order; at most `settings.functional_max_pages` (drop use case pages with the fewest steps first, they stay sections); `report` = `{"engine": "functional", "depth", "pages", "use_cases", "templates_used", "steps_total", "removed_sentences", "leaks_fixed", "leaks_replaced", "unknowns": {kind: {"open", "resolved", "report_only"}}, "meter", "totals", "stats"}`; `functional_model` = `{"use_cases": [...], "rules": [...], "state_machines": [...], "permission_matrix": {...}, "scenarios": {...}, "unknowns": [...]}` (all `model_dump(by_alias=True)`).
- `run.py` functional branch: status `UNDERSTANDING` → `DETERMINING_STRUCTURE` (after `understand`, via `on_stage`) → `GENERATING` → save with `wiki_type="functional"`, `engine="functional"`, `brief`, `functional_model`, `run_report`.
- `ECHO["fn.page"]` → one sentence per `[E<n>]` record: `"Record {n} is part of the system [E{n}]."`, at most 5.

- [ ] **Step 1: Write the failing tests**

```python
# test_und_fn_pages.py
async def test_leak_repaired_or_replaced():                              # AC-80
    page = FnPage(key="fn-uc--UC-ORD-02", title="t", section="Use Cases", importance="high", files=[], issues=[],
                  md="## Main Flow\n\nThe system calls OrderService.approve to finish [x.java:1-2]().\n\n"
                     "## Traceability\n\n| Item | Code |\n|---|---|\n| S2 | `OrderService.approve` [x.java:1-2]() |\n")
    run = Run.create(FakeLLM({"repair": "## Main Flow\n\nThe system still calls OrderService.approve.\n"}))
    out = await fix_leaks(run, page, u, snap)
    body, trace = out.md.split("## Traceability")
    assert "OrderService.approve" not in body and "Duyệt đơn" in body and "OrderService.approve" in trace

def test_find_leaks():
    assert find_leaks("Use `x.y` and order_service and OrderService.approve here.", u, snap) == ["order_service", "OrderService.approve"]

# test_und_engine_functional.py
async def test_functional_on_fixture():                                  # FA App. A e2e (fake LLM)
    run = Run.create(fixture_fake(), Settings(language="vi"))
    res = await generate_functional(run, FIXTURE_ROOT, depth="comprehensive", repo_name="order_app",
                                    url_ctx=RepoUrlContext(type="local", repo_url=FIXTURE_ROOT, default_branch="main"))
    keys = set(res.pages)
    cap = GOLDEN["capabilities"][0]["id"]
    assert {"fn-overview", f"fn-feature--{cap}", "fn-uc--UC-ORD-01", "fn-uc--UC-ORD-02", f"fn-rules--{cap}",
            "fn-lifecycle--Order", f"fn-tests--{cap}", "fn-open-questions"} == keys
    uc2 = res.pages["fn-uc--UC-ORD-02"].content
    assert "## Main Flow" in uc2 and "## Traceability" in uc2 and "OrderService.approve" not in uc2.split("## Traceability")[0]
    assert "Inconsistency" in res.pages[f"fn-rules--{cap}"].content
    assert "stateDiagram-v2" in res.pages["fn-lifecycle--Order"].content
    assert "Coverage is estimated from test names." in res.pages[f"fn-tests--{cap}"].content
    for p in res.pages.values():                                          # no page sentence without evidence
        for para in body_paragraphs(p.content):                           # helper: paragraphs outside tables/code/headings/Traceability
            assert "[evidence](" in para or para.startswith(("|", ">", "-")), (p.id, para)
    assert res.report["meter"]["uc.phrase"]["max_in"] <= 4000 and res.report["meter"]["extract"]["max_in"] <= 8000

async def test_functional_concise_has_no_use_case_pages():
    ...
    assert not [k for k in res.pages if k.startswith("fn-uc--")]
    assert "### " in res.pages[f"fn-feature--{cap}"].content

async def test_run_task_functional(monkeypatch):
    # like test_run_task_saves_cache, with wiki_type="functional"
    ...
    assert c.wiki_type == "functional" and c.functional_model["use_cases"][0]["id"] == "UC-ORD-01"
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fn_pages.py tests/backend/understanding/test_und_engine_functional.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement** `fn_pages.py`, `engine_functional.py`, the functional branch of `run.py` and the ECHO entry.
- [ ] **Step 4: Run to verify pass**, then the **regression** command.
- [ ] **Step 5: Run the full new suite.**

---

