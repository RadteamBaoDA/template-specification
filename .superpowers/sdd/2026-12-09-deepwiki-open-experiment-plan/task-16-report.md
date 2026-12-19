# Task 16 report: writer (A7)

Status: DONE_WITH_CONCERNS

## Files
- Created `api/services/wiki/understanding/writer.py`
- Edited `api/services/wiki/understanding/fake.py`: added ECHO entries `write.page`, `write.section`, `write.purpose` (with helpers `_outline_lines`, `_source_labels`, `_section_text`, `_echo_write_page`, `_echo_write_section`). Re-read the file before the edit; the other workers' `plan.A` / `plan.B` entries and their helpers are untouched.
- Created `tests/backend/understanding/test_und_writer.py` (13 tests: the brief's 9 plus unfinished retry, nested-bracket citation, section retry, `write_section`, and G3).
- CRLF check: 0 CR bytes in all three files.

## Deviations from the brief
1. Order of steps: I wrote `writer.py` and the ECHO entries before the test file, so I did not see the tests fail first. All tests passed on the first run.
2. Section-mode item budget: items are cut so the whole user prompt (header plus items) is at most `B(writer)`, measured with empty items. The brief says "items cut to B(writer)", which would let the header push the prompt past B. G3 passes with this rule.
3. Blocks 1 and 7 are never assigned as items in section mode, because `render()` already puts them in `<shared>`.
4. Citation label in the system text is `[path:a-b]()` (PC-29), not `[repo/path:a-b]()` as in the GA skeleton.
5. Signatures without a `language` argument take it from `run.settings.language`. `write_section` takes no `related`, so it passes `[]`; validation repair calls therefore get no related pages.
6. The `write.purpose` call is guarded the same way as section calls and uses the 2000-token cap.

## Concerns
- `asyncio.gather` in section mode does not catch exceptions. If one section call fails after `Run` retries, `write_page` raises. The caller (A10 / task runner) must catch this; the brief does not say how.
- Empty output is not retried (per spec); an empty section leaves its H2 out of the join, so validation must call `write_section` for missing sections.
- Pytest prints PytestWarning for the sync tests because the module sets `pytestmark = pytest.mark.asyncio` (as the rules require). Same as other modules in this folder.

## Test output
```
tests/backend/understanding/test_und_writer.py: 13 passed
full suite tests/backend/understanding: 114 passed, 12 warnings in 3.35s
```
