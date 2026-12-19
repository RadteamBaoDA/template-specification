# Task 14 report: context assembly (A6)

Status: DONE

## Files
- Created `api/services/wiki/understanding/context.py` (CAPS, Context, trim_body, cut_body, excerpt, assemble, render).
- Created `tests/backend/understanding/test_und_context.py` (9 tests; the brief's `...` bodies completed, assertions unchanged).
- No other files edited. `model.py`, `llm.py`, `frame.py`, `files.py` not changed.
- Inputs used: `Slot` (frame.py, Task 12), `Snapshot` (files.py: `dict[str, SourceFile]`, the brief's "Snapshot"), `fan_in` (graph.py), `Settings.B` / `with_budget` / `tok` (llm.py), records from model.py. Task 13 records are not needed; no wait was required.

## Deviations and calls (not fixed by the brief)
- **Block 7 haystack excludes block 4.** The brief says glossary terms are matched in blocks 1-6, but block 4 is built last because its limit depends on the spare left by block 7. Block 7 therefore matches in blocks 1, 2, 3, 5, 6.
- **`render(ctx, digest="")`.** `Context` has no digest field, so the caller passes `u.brief.digest` as an optional argument. `shared` = block 1 + block 7 + digest; `context` = blocks 2-6.
- **Block 2 row key is `fact.id`** (`kind:key`), sorted by `(id, label)`. The brief's `{key}` is read as the fact id, which is what `Slot.facts` holds. Duplicate-id facts are all kept (page order, then `u.facts` order).
- **Block 2 overflow:** rows are kept greedily with a reserve of `tok("+N more (generated table)")` for the full row count. Any cut sets `complete_1_3 = False`.
- **Block 3 component "key symbols"** = `ComponentSummary.interfaces` names (that record has no `key_symbols`). File summaries use `key_symbols`.
- **Block 5** uses `call` edges only (link edges are not included). Neighbours that are already page symbols are excluded, because their bodies are in block 4.
- **Stop-at-first-misfit** in blocks 3, 4, 5, 6 and 7 (keeps order deterministic).
- **`complete_1_3` = False** when block 1 is reduced or dropped, block 2 overflows, or block 3 stops early.
- **`cut_body(lines, start)`**: `start` is accepted for the signature but unused, since lines keep their text and the label comes from the caller.
- **`trim_body`** drops only leading blank, comment, and import/package/using/`from … import` lines. Later comments are kept.
- **Test-first order not followed.** I wrote `context.py` before running the tests, so I did not see them fail first. They passed on the first run after implementation.
- **`test_allowed_set`**: the brief's body label `a/c.py:1-150` is also a summary source in the fixture. I checked separately that block 4 really includes `a/c.py::f0` (label `a/c.py:1-150`), so the assertion tests the block 4 path.

## Test output tail
```
tests/backend/understanding/test_und_context.py::test_caps_and_rollover PASSED
tests/backend/understanding/test_und_context.py::test_overflow_row PASSED
tests/backend/understanding/test_und_context.py::test_body_cut_and_label PASSED
tests/backend/understanding/test_und_context.py::test_determinism PASSED
tests/backend/understanding/test_und_context.py::test_allowed_set PASSED
tests/backend/understanding/test_und_context.py::test_trim_body PASSED
tests/backend/understanding/test_und_context.py::test_cut_body_keeps_line_text PASSED
tests/backend/understanding/test_und_context.py::test_excerpt_format PASSED
tests/backend/understanding/test_und_context.py::test_render_splits_shared_and_context PASSED
9 passed, 1 warning in 3.26s

Full new suite (tests/backend/understanding -q): 94 passed, 7 warnings in 3.45s
Regression (5 files): 49 passed, 2 warnings in 3.42s
Encoding: context.py and test_und_context.py: 0 CR bytes, no BOM.
```
