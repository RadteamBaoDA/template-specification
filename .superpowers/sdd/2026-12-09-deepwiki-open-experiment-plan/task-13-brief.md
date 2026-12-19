### Task 13: Planner — pass A, pass B, post-processing, fallback (A5)

`difficulty: hard` — many small rules over LLM output; AC-13.
Checks covered: AC-13; GA App. A "planner post-processing and fallback"; Review Focus 1.

**Files:**
- Create: `api/services/wiki/understanding/planner.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["plan.A"]`, `ECHO["plan.B"]`)
- Test: `tests/backend/understanding/test_und_planner.py`

**Interfaces:**
- Consumes: `Run`, `tok` (Task 2); `Slot`, `SECTIONS`, `TITLES`, `slot_key` (Task 12); `Understanding`; `bm25_scores`, `text_words`.
- Produces:
  - Schemas: `ASlot{key: str, title: str = "", purpose: str = "", importance: Literal["high","medium","low"] = "medium", merge_into: str | None = None}`, `ATopic{title: str, purpose: str = "", components: list[str] = [], keywords: list[str] = []}`, `PassA{slots: list[ASlot] = [], topics: list[ATopic] = []}`, `BPage{page_key: str, files: list[str] = [], related: list[str] = []}`, `PassB{pages: list[BPage] = []}`.
  - `slot_row(s: Slot, u) -> str` — `f"{s.key} | {s.section} | {s.doc_type} | {s.scope or '-'} | {'required' if s.required else 'optional'} | {purposes} | {fact counts}"`; purposes = component summary purposes of the scope (repo summary purpose for repo-scope slots), cut to 200 chars; fact counts = `kind=n` sorted.
  - `async def pass_a(run, slots, u, depth) -> PassA | None` — batches per A5 (≤ 60 rows and fits `B(planner)` → one batch; else one batch per section; a section over the budget → chunks of rows with the section header repeated); prompt exactly the GA §6.1 skeleton with `<shared>` = `u.brief.digest` + repo summary purpose/architecture style, `<sections>` = `SECTIONS`, `<rules>` with topics `5` (comprehensive) or `0` (concise); `step="plan.A"`; outputs merged (slots by key, last wins; topics concatenated); any batch None → None.
  - `async def pass_b(run, pages: list[Slot], u, settings) -> None` — `need` = topic pages + pages with `len(cand_files) > 25`; topic candidates: files of the topic's components ranked by BM25(keywords, file purpose + key symbol names) then fan-in, cut to 40; `per_call = max(1, min(8, B(planner) // largest candidate list tokens))`; groups of `per_call` pages in parallel, `step="plan.B"`, prompt lists per page `<page key=… title=…>` + numbered candidates `n. path — purpose`; answer files kept only if in that page's candidates (AC-13), cut to 25; related kept only if a planned key. Invalid answer → code selection for that group. All other pages (code): `files = cand_files[:25]`, `symbols` = cand symbols whose file is in `files`, cut to 40.
  - `related_by_code(pages, u) -> None` — for pages without `related`: up to 5 other pages with the largest `|components ∩| + |facts ∩|` (> 0), ties by key.
  - `post(pages: list[Slot], plan: PassA | None, u, depth, settings) -> tuple[list[Slot], list[str]]` (issues):
    1. drop `plan.slots` whose key is not a slot key; drop `merge_into` naming an unknown key, a slot in another section or doc type, or a required slot on either side (AC-13);
    2. a slot the plan left out keeps its frame values (required ones are therefore "reinserted");
    3. topics: concise → none; comprehensive → at most 5, components filtered to known keys (a topic with none left is dropped); key `slot_key("topic", slug(title))`, section Topics, outline `topic`, cand files as in pass B;
    4. merges: the target keeps its key; the source key goes to `aliases`; files/facts/symbols are unioned (order kept, dedupe);
    5. drop non-required pages with no `cand_files` and no `facts`;
    6. title empty or duplicate → `TITLES[lang][doc_type]` (component → its key; topic duplicates get ` (2)`); titles cut to 80, purposes to 300;
    7. sort by (`SECTIONS` index, importance high→low, title) and set `number` 1…n;
    8. more than `settings.max_pages` → drop non-required pages, topic pages first, then lowest importance, then highest number;
    9. comprehensive: one index page per section with ≥ 1 page: key `index--<section lower>`, doc_type `index`, title = section name, required True, no outline, placed first in its section.
  - `fallback(slots, u) -> list[Slot]` — titles from `TITLES`/component key, purpose = component summary purpose (or repo purpose), importance by rank: top third of the list `high`, middle third `medium`, rest `low` (`ceil(n/3)` per band); issue `planner_fallback`.
  - `async def plan_wiki(run, u, slots, depth) -> tuple[list[Slot], list[str]]` — `pass_a` → `post` (or `fallback` + `post(…, None, …)` when None) → `pass_b` → `related_by_code`.
  - `ECHO["plan.A"]` → every slot key from the `<slots>` lines with title = key, importance `medium`, topics `[]`; `ECHO["plan.B"]` → for each `<page key=…>` the first 3 numbered candidates.

- [ ] **Step 1: Write the failing tests**

```python
async def test_pass_a_unknown_names_dropped():                       # AC-13
    answer = {"slots": [{"key": "overview", "title": "Tổng quan hệ thống", "importance": "high"},
                        {"key": "invented", "title": "Made up"},
                        {"key": "component--api", "title": "API", "merge_into": "component--domain"},
                        {"key": "component--domain", "title": "Domain", "merge_into": "overview"}],
              "topics": [{"title": "Error handling", "components": ["api", "ghost"], "keywords": ["error"]},
                         {"title": "Ghost topic", "components": ["ghost"]}]}
    pages, issues = await plan_wiki(Run.create(FakeLLM({"plan.A": json.dumps(answer), "plan.B": "{}"}, echo=True)),
                                    u, build_frame(u, "comprehensive"), "comprehensive")
    keys = [p.key for p in pages]
    assert "invented" not in keys and "topic--Ghost-topic" not in keys and "topic--Error-handling" in keys
    assert "component--api" not in keys and "component--api" in next(p for p in pages if p.key == "component--domain").aliases
    assert next(p for p in pages if p.key == "overview").title == "Tổng quan hệ thống"
    assert next(p for p in pages if p.key == "component--domain").title == "Domain"   # merge into required overview refused

async def test_required_reinserted_and_numbered():
    answer = {"slots": [{"key": "component--api", "title": "API", "importance": "high"}]}
    pages, _ = await plan_wiki(run_with(answer), u, build_frame(u, "concise"), "concise")
    assert {"overview", "architecture", "key_flows"} <= {p.key for p in pages}
    assert [p.number for p in pages] == list(range(1, len(pages) + 1))

async def test_pass_a_invalid_gives_fallback():
    run = Run.create(FakeLLM({"plan.A": "not json", "plan.A.repair": "still not", "plan.B": "{}"}, echo=True))
    pages, issues = await plan_wiki(run, u, build_frame(u, "comprehensive"), "comprehensive")
    assert "planner_fallback" in issues
    comps = [p for p in pages if p.doc_type == "component"]
    assert [p.importance for p in comps] == ["high", "medium", "low"]

async def test_pass_b_files_filtered():
    # a component slot with 30 candidate files; plan.B answers 2 real files, 1 invented file, related ["nope", "overview"]
    ...
    assert p.files == [real1, real2] and p.related == ["overview"]

async def test_concise_has_no_topics_and_no_index():
    ...
    assert not [p for p in pages if p.doc_type in ("topic", "index")]

async def test_comprehensive_index_pages():
    ...
    idx = [p.key for p in pages if p.doc_type == "index"]
    assert idx == ["index--overview", "index--architecture", "index--components", "index--flows", "index--operations"]

async def test_max_pages():
    # Settings(max_pages=5); comprehensive frame: overview, architecture, key_flows, configuration + 8 component pages
    pages, _ = await plan_wiki(Run.create(FakeLLM(echo=True), Settings(max_pages=5)), u8,
                               build_frame(u8, "comprehensive"), "comprehensive")
    non_index = [p for p in pages if p.doc_type != "index"]
    assert {"overview", "architecture", "key_flows", "configuration"} <= {p.key for p in non_index}
    assert len(non_index) == 5
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_planner.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `planner.py` and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

