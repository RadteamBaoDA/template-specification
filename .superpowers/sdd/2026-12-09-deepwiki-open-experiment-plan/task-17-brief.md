### Task 17: Validation and repair (A9)

`difficulty: hard` — citation parsing edge cases and one repair round.
Checks covered: AC-11; G2; Review Focus 6.

**Files:**
- Create: `api/services/wiki/understanding/validate.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["repair"]`)
- Test: `tests/backend/understanding/test_und_validate.py`

**Interfaces:**
- Consumes: `Run`; `Slot`; `Context`; `Snapshot`; `write_section` (Task 16); `TITLES` (Task 12).
- Produces:
  - `@dataclass class Citation: span: tuple[int, int]; path: str; a: int | None; b: int | None; form: str` (`form` ∈ `sources_line`, `link`, `bare`, `whole_file`).
  - `PATH = r"(?:[^\[\]\s:()]|\[[^\[\]\s]*\])+"` (one nested bracket level, e.g. `src/app/[owner]/[repo]/page.tsx`).
  - `parse_citations(md: str) -> list[Citation]` — forms: `[PATH:a-b]()` and `[PATH:a]()` (link; inside a `Sources:` line form `sources_line`); `[Sources: PATH:a-b, PATH:c-d]()` (each one a citation); bare `PATH:a-b` where PATH contains `/` or `.` and is not inside a link; whole-file `[PATH]()` where PATH contains `/` or an extension. Code spans and fenced code blocks are skipped.
  - `check(c: Citation, snap: Snapshot, allowed: set[str]) -> tuple[bool, bool]` — valid = path in snapshot (not skipped) and `1 ≤ a ≤ b ≤ len(lines)` (whole-file: path exists); grounded = valid and overlaps an allowed label of the same path (whole-file: any allowed label of that path).
  - `remove_bad(md, cites, results) -> str` — removes citations that are invalid or not grounded (PC-18); a `Sources:` line left without citations is removed.
  - `fix_links(md: str, page_keys: set[str]) -> str` — `[text](target)` where target is not `http(s)://`, not `#…`, not empty and not a page key → `text`.
  - `MERMAID_TYPES = ("graph", "flowchart", "sequenceDiagram", "classDiagram", "stateDiagram", "stateDiagram-v2", "erDiagram", "gantt", "pie", "journey", "mindmap", "timeline")`; `mermaid_ok(block: str) -> bool` — first non-empty line starts with a known type; `()`, `[]`, `{}` balanced; even number of `"`.
  - `sections(md: str) -> list[tuple[str, str]]` — (H2 title, body) in order; text before the first H2 belongs to `""`.
  - `missing_sections(md, page, language) -> list[str]` — outline titles absent (case-insensitive; aliases = the same title in `TITLES` of other languages is not needed for outlines, so compare the English outline title and its translation if `page.outline` was translated).
  - `strip_fact_markers(md, page) -> str` — `[F:<key>]` naming a fact not in `page.facts` is removed.
  - `@dataclass class Validation: md: str; counts_raw: dict[str, int]; counts_final: dict[str, int]; issues: list[str]; failed: bool` (counts keys `total, valid, grounded`).
  - `REPAIR_PROMPT = "SYSTEM You fix one section of a wiki page. Keep its meaning; fix only the listed problems. Cite only labels from <allowed> as [label](). Output the section only, starting with its \"## \" heading.\nUSER <problems>{problems}</problems>\n<allowed>{labels}</allowed>\n<section>\n{draft}\n</section>"` (labels sorted, cut to the 200 of the same paths as the draft's citations, then others).
  - `async def validate_page(run, md, page, ctx, snap, page_keys, *, depth, write_missing) -> Validation`:
    1. `counts_raw` from the draft; remove bad citations; `fix_links`; `strip_fact_markers`;
    2. problems per section: zero valid citations in a section that has text (code-built tables excluded), failing Mermaid; page problems: missing sections, zero valid citations on the page, `len(md) < settings.min_chars`;
    3. one round: each failing section → one `step="repair"` call in parallel, replacing that section; each missing section → `write_missing(section)`; `len < min_chars` alone is not repaired (issue `short_page`); re-run step 1–2 once;
    4. still zero valid citations on the page → `failed=True`; failing Mermaid → replaced by ```` ```text ```` block + line `"Diagram could not be checked and is shown as text."`; other problems → issues (`missing_section:<title>`, `no_citation_section:<title>`);
    5. `counts_final` from the final text.
  - `ECHO["repair"]` → the `<section>` body with `Sources: [<first allowed label>]()` appended.

- [ ] **Step 1: Write the failing tests**

```python
def test_citations_nested_brackets():
    md = "Text.\nSources: [src/app/[owner]/[repo]/page.tsx:1-5](), [api/x.py:3-4]()\nSee api/y.py:2-3 and [api/z.py]()."
    got = [(c.path, c.a, c.b, c.form) for c in parse_citations(md)]
    assert got == [("src/app/[owner]/[repo]/page.tsx", 1, 5, "sources_line"), ("api/x.py", 3, 4, "sources_line"),
                   ("api/y.py", 2, 3, "bare"), ("api/z.py", None, None, "whole_file")]

def test_code_spans_ignored():
    assert parse_citations("Call `a/b.py:1-2` here.\n```\nx/y.py:1-2\n```") == []

async def test_fabricated_and_out_of_range_removed():                       # AC-11
    md = ("## Purpose and Scope\n\nGood.\nSources: [a.py:1-3]()\n\n"
          "## Details\n\nBad.\nSources: [ghost.py:1-2](), [a.py:50-60](), [a.py:8-9]()\n")
    # snapshot a.py has 20 lines; allowed = {"a.py:1-5"}
    v = await validate_page(run_echo, md, page_two_sections, ctx_allowed, snap, {"p"}, depth="concise", write_missing=never)
    assert v.counts_raw == {"total": 4, "valid": 2, "grounded": 1}
    assert "ghost.py" not in v.md and "a.py:50-60" not in v.md and "a.py:8-9" not in v.md   # 8-9 valid but not grounded
    assert v.counts_final["valid"] == v.counts_final["grounded"] == v.counts_final["total"]

async def test_repair_one_round_then_failed():
    run = Run.create(FakeLLM({"repair": "## Details\n\nStill nothing.\n"}))
    md = "## Purpose and Scope\n\nNo cites.\n\n## Details\n\nNo cites.\n"
    v = await validate_page(run, md, page_two_sections, ctx_allowed, snap, set(), depth="concise", write_missing=never)
    assert v.failed and sum(1 for s, _, _ in run.llm.calls if s == "repair") == 2   # both sections, one round

async def test_missing_section_written_in_section_mode():
    ...
    assert "## Details" in v.md and calls == ["Details"]

def test_links_and_mermaid():
    assert fix_links("[A](overview) [B](nope) [C](https://x) [D](#h)", {"overview"}) == "[A](overview) B [C](https://x) [D](#h)"
    assert mermaid_ok("graph TD\n a[x] --> b(y)") and not mermaid_ok("graph TD\n a[x --> b") and not mermaid_ok("hello")

async def test_bad_mermaid_becomes_text():
    ...
    assert "```text" in v.md and "Diagram could not be checked" in v.md
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_validate.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `validate.py` and the ECHO entry.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

