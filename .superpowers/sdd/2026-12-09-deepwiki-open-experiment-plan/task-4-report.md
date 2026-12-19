# Task 4 report: per-file extraction with chunking and quote grounding

Status: BLOCKED (one assertion in `test_split_chunks` cannot pass with the brief's rule; see Blocker)

## Files
- Created `api/services/wiki/understanding/extract.py`
- Created `tests/backend/understanding/test_und_extract.py` (9 tests)
- Edited `api/services/wiki/understanding/fake.py`: added `ECHO["extract"]` and `ECHO["summarize.reduce"]`. Another worker had already added `rollup.component` and `rollup.repo` to the same dict; those entries are untouched.
- No edits to Task 1-3 modules. No edits to the six protected files.

## Blocker: `test_split_chunks` assertion conflicts with the brief's boundary rule
The brief says boundaries are lines with indentation ≤ 4 columns. The test's fixture has `    x = 1` lines (indent 4), and the test expects `(1,31),(32,62)` at limit 100. Under the literal rule the result is `[(1,34),(35,62)]`, because every 4-space line is a boundary and the greedy pack reaches line 34.

Scratch check, not in the repo:
- Literal ≤ 4 rule: limit 100 gives `[(1,34),(35,62)]`, which fails the expected value. Limit 200 gives `[(1,62)]`, which passes.
- Indent-0-only boundaries: both limit values pass, `[(1,31),(32,62)]` and `[(1,62)]`.

The second assertion on `big` (`ch[1][0] == ch[0][1] - 19`) cannot pass under any boundary rule. With limit 60 and 3-token lines, one window holds at most 20 lines, so the first window is `(1,20)`. A 20-line overlap then requires the next window to start at line 1, which does not advance. Under the literal rule the next window starts at 21. Under indent-0 it starts at 2.

Decision needed from the planner: either the boundary rule ("≤ 4" vs "< 4" or "0") or the overlap assertion. I did not edit the assertion and did not special-case the code. The implementation follows the brief text, so the current failure is the literal-rule result.

## Deviations and choices
- Test `test_ground_short_quote_dropped`: the brief's second quote `"line 3 x"` has 6 non-space characters, so it is a short quote, not an ungrounded one. I used `"line 3 is wrong here"` (16 non-space characters, not in the file) so the assertions `facts_dropped_short_quote == 1` and `facts_dropped_ungrounded == 1` hold.
- Test bodies with `...` were filled from the brief's comments. Assertions are unchanged.
- `ground()` strips `NNNN| ` prefixes per line (regex `^[ \t]*\d{1,6}\| ?`). Stored `Fact.quote` is the cleaned quote.
- `split_chunks` counts tokens per line and sums them via prefix sums, not by tokenizing the joined text. For `words` and for typical tiktoken use this is within a token or two of the joined count. The whole-file check still uses `tok("\n".join(lines))` as the brief says. This keeps chunking near O(n).
- `extract_file` calls `assign_functions` on its own facts, so `Fact.fn` is set. The brief does not say to; it is idempotent for later callers.
- Reduce step: called only when two or more chunks returned a result. A single surviving chunk is used directly. Reduce parts list only the chunks that returned a result. If the reduce call returns None, the summary is `degraded=True`, `purpose=None`, key symbols are the union of the chunk key symbols, and `stats.extract_degraded` is NOT set (it only counts the all-chunks-failed case).
- Fact range: `start` must be in `1..n` or the fact is counted as ungrounded. `end = min(max(end, start), n)`.
- Function dedupe key `(qualified or name, start)` and fact dedupe key `(kind, key, start)` run on raw answers before validation.
- `Function.id` = `f"{path}::{qualified}"`, matching the graph test convention. Two overloads with the same qualified name in one file share an id; the later graph stage should be aware of this.
- `stats.extract_calls` counts chunk calls to the `extract` step (not the reduce call).

## Concerns
- Test budgets 200 and 400 are below the prompt overhead (625 tokens for the fixed prompt, measured). The limit goes negative and every line becomes its own chunk. The tests still pass but exercise this degenerate case, not a normal one. Default limit is 5375 tokens (`min(9000, 6000) - 625`).
- The prompt's `NNNN| ` prefixes are not counted against the per-chunk limit (the brief counts only the raw text), so a chunk can run over budget by the prefix tokens.

## Checks
- CRLF: `extract.py`, `test_und_extract.py`, `fake.py` each have 0 `\r`.
- Scratch scripts under the session scratchpad only; nothing added to the repo.

## Test output (tail)
```
FAILED tests/backend/understanding/test_und_extract.py::test_split_chunks - AssertionError: assert [(1, 34), (35, 62)] == [(1, 31), (32, 62)]
1 failed, 56 passed, 7 warnings in 3.51s
```
Test file alone: 8 passed, 1 failed (`test_split_chunks`). Command: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider`
