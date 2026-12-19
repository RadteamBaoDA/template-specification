### Task 4: Per-file extraction with chunking and quote grounding

`difficulty: hard` — LLM prompt, chunk merge and grounding edge cases interact.
Checks covered: GA "file chunking"; FA App. A quote grounding; Review Focus 1, 2.

**Files:**
- Create: `api/services/wiki/understanding/extract.py`
- Modify: `api/services/wiki/understanding/fake.py` (add `ECHO["extract"]`, `ECHO["summarize.reduce"]`)
- Test: `tests/backend/understanding/test_und_extract.py`

**Interfaces:**
- Consumes: `Run`, `tok`, `Settings` (Task 2); `SourceFile`, `Snapshot`, `Fact`, `Function`, `Call`, `FileSummary`, `KeySymbol`, `label`, `norm_ws` (Task 1).
- Produces:
  - `FACT_KINDS: dict[str, str]` — allowed kinds and their attrs, used in the prompt and as the filter:
    `ui.screen {template, title_key?}`, `ui.action {handler, label_key? | label?, form?}`, `ui.field {name, label_key? | label?, control}`, `ui.text {key? , text?, role}`, `ui.message {key? | text?, severity: error|warning|info|success}`, `ui.navigation {to}`, `ui.enable_condition {action, condition_text, kind: enabled|visible}`, `rule.validation {target, constraint: required|min|max|min_length|max_length|pattern|range|email|unique|custom, value?, message?, layer: ui|api|domain|db}`, `rule.guard {condition_text, negated, outcome: throw|return_error|redirect|message, message?, exception_type?, subjects[]}`, `rule.state_transition {entity, field, from[]?, to}`, `rule.calculation {target, expression_text}`, `auth.role {source}`, `auth.permission {subject, object, source: annotation|guard|config|template, layer: ui|api}`, `auth.filter {}`, `data.entity {table?, fields[{name, type, default?}], relations[{target, kind: composition|association}]}`, `data.enum {values[]}`, `data.table {comment}`, `data.column {table, type, nullable, default?, comment?}`, `data.effect {entity, op: create|read|update|delete, via}`, `notify.send {channel: email|sms|push|webhook, template?}`, `messaging.producer {topic, broker?}`, `messaging.consumer {topic, broker?}`, `job.scheduled {schedule, handler?}`, `contract.http.consumes {method, path}`, `contract.http.provides {method, path, handler}`, `config.value {name, value?}`.
  - pydantic schema `Extraction{purpose: str | None = None, key_symbols: list[KeySymbol] = [], side_effects: list[str] = [], notes: str = "", functions: list[XFunction] = [], facts: list[XFact] = []}` with `XFunction{name: str, qualified: str = "", start: int, end: int, calls: list[Call] = []}`, `XFact{kind: str, key: str, attrs: dict = {}, start: int, end: int, quote: str = ""}`; `SummaryOnly{purpose: str | None = None, key_symbols: list[KeySymbol] = [], side_effects: list[str] = [], notes: str = ""}`.
  - `number_lines(lines: list[str], start: int) -> str` — each line as `f"{n:4d}| {text}"`.
  - `ground(quote: str, lines: list[str], start: int, end: int) -> bool` (PC-3).
  - `split_chunks(lines: list[str], limit: int, tokf: Callable[[str], int] = tok) -> list[tuple[int, int]]` — 1-based inclusive ranges; boundaries at lines whose indentation is ≤ 4 columns (tab = 4), non-empty, and not starting with `}`, `)`, `]`; greedily pack segments while `tokf(text) ≤ limit`; a single segment over the limit is cut into line windows of at most `limit` tokens with a 20-line overlap between consecutive windows.
  - `build_extract_prompt(f: SourceFile, a: int, b: int) -> str` — exactly:
    ```
    SYSTEM  You extract facts from one source file for a code wiki. Use only the given text. Output one JSON object only.
            Lines are prefixed "NNNN| "; report original 1-based line numbers and never copy the prefixes into quotes.
            functions: every function, method and constructor: name, qualified ("Class.method", or name for free functions),
            start, end, calls [{name, line}]; write a call as "Type.method" when the receiver's type is declared in this file
            (field, parameter, constructor injection), else as written.
            facts: only these kinds: {one line per FACT_KINDS entry}. Each fact: kind, key, attrs, start, end, and quote:
            at least 8 characters copied verbatim from the cited lines.
            purpose ≤ 2 sentences; ≤ 8 key_symbols, each a name from functions; side_effects: I/O, state, external calls.
            JSON shape: {"purpose": "", "key_symbols": [{"name": "", "role": ""}], "side_effects": [], "notes": "",
                         "functions": [...], "facts": [...]}
    USER    <file path="{path}" lines="{a}-{b}" total="{len(lines)}">
            <source>
            {number_lines(lines[a-1:b], a)}
            </source>
            </file>
    ```
    (`SYSTEM`/`USER` are literal section headers in the single prompt string; the seam takes one string.)
  - `@dataclass class FileExtraction: path: str; summary: FileSummary; functions: list[Function]; facts: list[Fact]; stats: dict[str, int]`.
  - `async def extract_file(run: Run, f: SourceFile) -> FileExtraction`.
  - `async def extract_all(run: Run, snap: Snapshot) -> list[FileExtraction]` — `asyncio.gather` over files of kind `code`/`config`, not test, not skipped (the `Run` semaphore bounds concurrency); results sorted by path.
  - `assign_functions(facts: list[Fact], functions: dict[str, Function]) -> None` — sets `fact.fn` to the innermost function of the same path with `start ≤ fact.start ≤ end` (smallest range; ties → larger start).
  - Stats keys: `extract_calls, chunked_files, partial_files, extract_degraded, code_summaries, facts_kept, facts_dropped_ungrounded, facts_dropped_short_quote, facts_dropped_kind, functions_kept, functions_dropped`.

Rules for `extract_file`:
- fewer than 3 non-blank lines in `f.lines` → no call; `FileSummary(path, purpose=None, sources=[label(path,1,max(1,n))])`, `stats.code_summaries=1`.
- `limit = min(run.settings.B("summarizer"), run.settings.file_max_tokens) − tok(build_extract_prompt(f, 1, 0))`; whole file if `tok("\n".join(lines)) ≤ limit`, else `split_chunks`; more than `max_chunks` → keep the first 8, `partial=True`.
- Each chunk: `run.call_json(prompt, Extraction, step="extract")`. None for the only/each chunk → that chunk contributes nothing; all None → `degraded=True` summary (`purpose=None`), `stats.extract_degraded=1`.
- Several chunks: one `run.call_json(reduce_prompt, SummaryOnly, step="summarize.reduce")` with prompt `SYSTEM You merge partial summaries of one source file. JSON only: {"purpose","key_symbols","side_effects","notes"}, same limits.\nUSER <file path="…" total="…">` + one `<part lines="a-b">purpose; key symbols</part>` per chunk + `</file>`. Functions/facts of chunks are concatenated; duplicates by `(qualified, start)` / `(kind, key, start)` dropped.
- Function kept when `1 ≤ start ≤ end ≤ n` and `name` occurs in lines `start … min(end, start+5)`; `qualified` defaults to `name`; calls with a line outside `[start, end]` dropped.
- Fact kept when kind ∈ `FACT_KINDS` (else `facts_dropped_kind`), quote has ≥ 8 non-space chars (else `facts_dropped_short_quote`), `ground()` holds (else `facts_dropped_ungrounded`); `end` clamped to `n`.
- `summary.key_symbols` truncated to 8; `sources = [label(path,1,n)] + [label(path, fn.start, fn.end) for key symbols whose name matches a kept function's name]`.

`ECHO["extract"]` returns `'{"purpose": null, "functions": [], "facts": []}'`; `ECHO["summarize.reduce"]` returns `'{"purpose": "Merged summary", "key_symbols": []}'`.

- [ ] **Step 1: Write the failing tests**

```python
LINES = [f"line {i}" for i in range(1, 41)]
LINES[19] = "    if (order.getStatus() != OrderStatus.PENDING) {"

def test_ground_window_and_tolerance():
    q = "if (order.getStatus() != OrderStatus.PENDING) {"
    assert ground(q, LINES, 20, 20) and ground(q, LINES, 23, 25)       # ±3
    assert not ground(q, LINES, 10, 12)                                # right text, wrong place
    assert ground("  if (order.getStatus()   !=\n OrderStatus.PENDING) {", LINES, 20, 20)
    assert ground("  20| if (order.getStatus() != OrderStatus.PENDING) {", LINES, 20, 20)

async def test_ground_short_quote_dropped():
    # file of 12 lines; LLM returns facts with quotes "}" and "line 3 x"
    ...assert ex.stats["facts_dropped_short_quote"] == 1 and ex.stats["facts_dropped_ungrounded"] == 1

def test_split_chunks():
    lines = (["def a():"] + ["    x = 1"] * 30 + ["def b():"] + ["    y = 2"] * 30)
    words = lambda s: len(s.split())
    assert split_chunks(lines, 200, words) == [(1, 62)]
    assert split_chunks(lines, 100, words) == [(1, 31), (32, 62)]
    big = ["class C {"] + ["    z = 3;"] * 100 + ["}"]
    ch = split_chunks(big, 60, words)
    assert ch[0][0] == 1 and ch[1][0] == ch[0][1] - 19   # 20-line overlap
    assert all(words("\n".join(big[a-1:b])) <= 60 for a, b in ch)

async def test_small_and_test_files_make_no_call():
    run = Run.create(FakeLLM())                     # any call would raise KeyError
    ex = await extract_file(run, sf("a.py", "x = 1\n\n\nx = 2\n"))   # 2 non-blank lines
    assert ex.summary.purpose is None and ex.stats["code_summaries"] == 1
    assert await extract_all(run, {"tests/test_a.py": sf("tests/test_a.py", "x\n" * 20)}) == []

async def test_extract_keeps_valid_and_drops_invalid():
    # 12-line file; answer has: function ok (2-4), function out of range (start 30), function whose name is not
    # on its lines, fact kind "foo.bar", one grounded fact inside the ok function, call with line 9 for function 2-4
    ...
    assert [f.qualified for f in ex.functions] == ["C.ok"]
    assert ex.functions[0].calls == []                       # call line outside the range dropped
    assert [f.kind for f in ex.facts] == ["rule.guard"] and ex.stats["facts_dropped_kind"] == 1
    assert ex.summary.sources == ["a.py:1-12", "a.py:2-4"]   # key symbol "ok" found

async def test_extract_degraded_on_bad_json():
    run = Run.create(FakeLLM({"extract": "sorry, no", "extract.repair": "still no"}))
    ex = await extract_file(run, sf("a.py", "x = 1\n" * 12))
    assert ex.summary.degraded and ex.functions == [] and ex.stats["extract_degraded"] == 1

async def test_chunked_file_reduce():
    # Settings.with_budget("summarizer", 400) and a 300-line file → ≥ 2 extract calls + 1 summarize.reduce
    ...
    steps = [s for s, _, _ in fake.calls]
    assert steps.count("extract") >= 2 and steps.count("summarize.reduce") == 1 and ex.summary.chunks >= 2

async def test_max_chunks_partial():
    # Settings.with_budget("summarizer", 200), 2000-line file → exactly 8 extract calls, partial True
    ...
```

(Fill the `...` with the inputs described in the comment; each FakeLLM answer is a JSON string built with `json.dumps`.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_extract.py -v -p no:cacheprovider` → FAIL.
- [ ] **Step 3: Implement `extract.py`** per the rules above; add the two ECHO entries.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

