### Task 14: Context assembly (A6)

`difficulty: normal` — deterministic code with given caps.
Checks covered: GA App. A "context caps, rollover and determinism"; AC-14 inputs.

**Files:**
- Create: `api/services/wiki/understanding/context.py`
- Test: `tests/backend/understanding/test_und_context.py`

**Interfaces:**
- Consumes: `Slot` (Task 12), `Understanding`, `Snapshot`, `label`, `tok`, `Settings`.
- Produces:
  - `CAPS = {1: .05, 2: .20, 3: .20, 4: .40, 5: .05, 6: .05, 7: .05}`.
  - `@dataclass class Context: blocks: dict[int, list[str]]; allowed: set[str]; source_hash: str; budget: int; used: dict[int, int]; complete_1_3: bool; symbols_included: int; symbols_total: int; items: list[tuple[int, str, str]]` (`items` = (block, name, text) for section assignment in Task 16).
  - `trim_body(lines: list[str]) -> list[str]` (FR-GEN-75 at experiment scope): drop leading lines that are blank, comments (`//`, `#`, `/*`, `*`, `*/`) or `import`/`package`/`from … import`/`using` lines; collapse runs of blank lines to one.
  - `cut_body(lines: list[str], start: int) -> str` — more than 150 lines → first 120 + `"… {n} lines omitted …"` + last 30; each line keeps its original text.
  - `excerpt(label: str, text: str) -> str` = `f'<source label="{label}">\n{text}\n</source>'`. Labels are repo-relative `path:a-b` (deepwiki-open citations use repo-relative paths; GA writes `repo/path:a-b` for multi-repo workspaces).
  - `assemble(page: Slot, u: Understanding, snap: Snapshot, settings: Settings, *, fixed_tokens: int) -> Context` with `B = settings.B("writer") − fixed_tokens` (caller passes `tok(system + page plan + outline)`):
    - block 1: repo summary as `purpose / domain / architecture_style / main flows`; over cap → purpose + architecture style only;
    - block 2: page facts sorted by key, one row each `| {key} | {k=v for the first 3 attrs} | [{label}]() |`; rows that do not fit → final row `+{n} more (generated table)`;
    - block 3: summaries of the page's components (scope) then of `page.files` in order, each `<summary of="{key or path}">{purpose}; key symbols: …</summary>`, until the cap;
    - block 5: signatures (first line of the function, stripped) of one-hop callers/callees of page symbols, ordered by fan-in desc then id, each an excerpt with label `path:start-start`;
    - block 6: text of the evidence ranges of page facts of kinds `config.value, data.table, data.column, ui.screen`, in fact order, as excerpts;
    - block 7: glossary entries of `u.brief.glossary` whose term occurs in blocks 1–6;
    - `spare = Σ_{b≠4} (cap_b − used_b)`; block 4: bodies of `page.symbols` in order, `trim_body` + `cut_body`, label = the function's real range, added while `used_4 + tok ≤ cap_4 + spare`;
    - `allowed` = excerpt labels ∪ evidence labels of facts in block 2 ∪ `sources` of summaries in block 3;
    - `source_hash = sha256("\n".join(sorted(allowed) + sorted(fact keys) + sorted(sha256 of page files)))`;
    - ties everywhere: path, then start line; `complete_1_3` = nothing cut from blocks 1–3; `symbols_total = len(page.symbols)`.
  - `render(ctx: Context) -> tuple[str, str]` — `(shared, context)`: shared = block 1 + block 7 + `u.brief.digest` (computed by caller), context = blocks 2–6 joined with blank lines.

- [ ] **Step 1: Write the failing tests**

```python
def test_caps_and_rollover():
    s = Settings().with_budget("writer", 10_000)
    ctx = assemble(page, u, snap, s, fixed_tokens=500)
    assert ctx.budget == 9_500
    for b in (1, 2, 3, 5, 6, 7):
        assert ctx.used[b] <= CAPS[b] * ctx.budget
    spare = sum(CAPS[b] * ctx.budget - ctx.used[b] for b in (1, 2, 3, 5, 6, 7))
    assert ctx.used[4] <= CAPS[4] * ctx.budget + spare
    assert ctx.used[4] > CAPS[4] * ctx.budget            # page with few facts → bodies use the spare

def test_overflow_row():
    # page with 400 facts → last block-2 row starts with "+" and ends with "more (generated table)"
    ...

def test_body_cut_and_label():
    # function with 300 lines at 10-309
    ...
    assert "… 150 lines omitted …" in body and '<source label="a/b.py:10-309">' in body

def test_determinism():
    a = assemble(page, u, snap, s, fixed_tokens=0)
    u2 = u.model_copy(update={"facts": list(reversed(u.facts)), "edges": list(reversed(u.edges))})
    b = assemble(page, u2, snap, s, fixed_tokens=0)
    assert a.blocks == b.blocks and a.allowed == b.allowed and a.source_hash == b.source_hash

def test_allowed_set():
    ctx = assemble(page, u, snap, s, fixed_tokens=0)
    assert fact_label in ctx.allowed and summary_source in ctx.allowed and body_label in ctx.allowed

def test_trim_body():
    assert trim_body(["// c", "import x;", "", "", "int a;", "", "", "int b;"]) == ["int a;", "", "int b;"]
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_context.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `context.py`.**
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

