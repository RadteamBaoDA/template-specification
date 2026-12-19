### Task 16: Writer — page mode, section mode, repetition and unfinished guards (A7)

`difficulty: hard` — two modes, retries and joins.
Checks covered: GA App. A "section mode assignment and join"; G3; Review Focus 5, 8.

**Files:**
- Create: `api/services/wiki/understanding/writer.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["write.page"]`, `ECHO["write.section"]`, `ECHO["write.purpose"]`)
- Test: `tests/backend/understanding/test_und_writer.py`

**Interfaces:**
- Consumes: `Run`, `tok`, `Settings` (Task 2); `Slot`, `OutlineSection` (Task 12); `Context`, `render` (Task 14); `GENERATED_DESC` (Task 15); `bm25_scores`, `text_words`.
- Produces:
  - `DEPTH_LIMITS = {"concise": {"h2": 4, "diagrams": 2, "out": 4000}, "comprehensive": {"h2": 6, "diagrams": 3, "out": 8000}}`.
  - `SYSTEM_PAGE` — the GA §8 SYSTEM text with `{language}`, `{h2}`, `{diagrams}` placeholders (language name via `api.services.wiki.prompts.language_name`).
  - `build_page_prompt(page: Slot, ctx: Context, digest: str, depth: str, language: str, related: list[tuple[str, str]], *, section: OutlineSection | None = None, items: list[str] | None = None) -> str` — GA §8 skeleton; `<outline>` has one line per section `- {title}: {purpose}`; `<generated>` lines `id: description`; section mode adds `<section title="{title}">` and asks for that section only, with `items` instead of the full context.
  - `fits(ctx: Context) -> bool` — `ctx.complete_1_3 and ctx.symbols_included >= min(10, ctx.symbols_total)`.
  - `assign_items(items: list[tuple[int, str, str]], outline: list[OutlineSection]) -> dict[str, list[str]]` — "Purpose and Scope" receives nothing; a block-2 row goes to the first section whose `uses` contains the fact kind; other items to the best `bm25_scores(text_words(name + text[:300]), [text_words(title + " " + purpose)])` section, ties → earlier section; a section without items still gets a call.
  - `strip_fence(md: str) -> str` — removes one wrapping ```` ```markdown ```` / ```` ``` ```` fence.
  - `is_repetitive(md: str) -> bool` and `is_unfinished(md: str, out_tokens: int, max_tokens: int) -> bool` (PC-19).
  - `dedupe_mermaid(md: str) -> str` — removes a Mermaid block identical to an earlier one.
  - `@dataclass class WriteResult: md: str; mode: str; issues: list[str]`.
  - `async def write_page(run: Run, page: Slot, ctx: Context, digest: str, depth: str, related: list[tuple[str, str]]) -> WriteResult`:
    - `max_tokens = min(run.settings.out("writer"), DEPTH_LIMITS[depth]["out"])`;
    - page mode when `fits(ctx)`: one `step="write.page"` call;
    - else section mode: one `step="write.section"` call per H2 except "Purpose and Scope", `max_tokens = min(out(writer), 2000)`, items of that section cut to `B(writer)`; then one `step="write.purpose"` call with header + first paragraph of every section + generated list; join in outline order; `dedupe_mermaid`;
    - after each call: `strip_fence`; empty output → issue `empty_output`; repetitive or unfinished → retry that call once (issue `retried_repetition` / `retried_unfinished`); still bad → keep it, issue `repetition` / `unfinished`.
  - `async def write_section(run, page, ctx, digest, depth, section: OutlineSection) -> str` — the section-mode call for one section (used by validation for missing sections).
  - ECHO entries: `write.page` → for each outline line `- T: P`, text `"## T\n\nT: P This part is described from {label}.\n\nSources: [{label}]()\n"` where `label` is the i-th `<source label="…">` of the prompt (cycling; none → no Sources line); `write.section` → same for the `<section title=…>` only; `write.purpose` → `"## Purpose and Scope\n\nThis page covers the listed sections.\n"`.

- [ ] **Step 1: Write the failing tests**

```python
async def test_page_mode_one_call():
    run = Run.create(FakeLLM(echo=True))
    r = await write_page(run, page, ctx_fits, "digest", "concise", [])
    assert r.mode == "page" and [s for s, _, _ in run.llm.calls] == ["write.page"]
    assert r.md.startswith("## Purpose and Scope")

async def test_section_mode_calls_and_order():
    run = Run.create(FakeLLM(echo=True))
    r = await write_page(run, page, ctx_not_fits, "digest", "concise", [])
    steps = [s for s, _, _ in run.llm.calls]
    assert r.mode == "section" and steps.count("write.section") == len(page.outline) - 1 and steps[-1] == "write.purpose"
    assert [l for l in r.md.splitlines() if l.startswith("## ")] == ["## " + s.title for s in page.outline]

def test_assign_items():
    outline = OUTLINES[("architecture", "concise")]
    got = assign_items([(2, "contract.http.provides:GET /x", "| GET /x |"), (4, "OrderController.list", "list orders")], outline)
    assert got["Endpoints"] == ["| GET /x |"] and got["Purpose and Scope"] == []

def test_repetition_ignores_citations():
    md = "\n\n".join(f"Paragraph {i} about a different thing number {i}.\nSources: [api/services/wiki/tasks.py:10-20]()" for i in range(5))
    assert not is_repetitive(md)
    assert is_repetitive(("The same sentence repeats again and again in this output text. " * 4))

def test_unfinished():
    assert is_unfinished("## A\n\nThe text stops in the middle of", 3990, 4000)
    assert not is_unfinished("## A\n\nDone.", 3990, 4000) and not is_unfinished("## A\n\nno end", 100, 4000)

async def test_retry_on_repetition_then_ok():
    bad = "## Purpose and Scope\n\n" + "Loop loop loop loop loop loop loop loop loop loop loop. " * 5
    run = Run.create(FakeLLM({"write.page": [bad, "## Purpose and Scope\n\nFine.\n"]}))
    r = await write_page(run, page, ctx_fits, "d", "concise", [])
    assert r.md.endswith("Fine.\n") and "retried_repetition" in r.issues

async def test_empty_output():
    r = await write_page(Run.create(FakeLLM({"write.page": ""})), page, ctx_fits, "d", "concise", [])
    assert r.md == "" and "empty_output" in r.issues

def test_strip_fence_and_dedupe():
    assert strip_fence("```markdown\n## A\n```") == "## A"
    m = "```mermaid\ngraph TD\n a-->b\n```"
    assert dedupe_mermaid(f"## A\n{m}\n## B\n{m}\n").count("graph TD") == 1

async def test_g3_small_budget_prompt_cap():
    s = Settings().with_budget("writer", 10_000)
    run = Run.create(FakeLLM(echo=True), s)
    ctx = assemble(big_page, u, snap, s, fixed_tokens=tok(SYSTEM_PAGE))
    await write_page(run, big_page, ctx, "d", "comprehensive", [])
    assert max(r.prompt_tokens for r in run.meter.records) <= 10_000 + s.out("writer")   # B is input-only
```

(The last assertion is loose on purpose; Task 25 reports the exact largest prompt.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_writer.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `writer.py` and the ECHO entries.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

