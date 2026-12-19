# Task 3 report: plain-code parsers

Status: DONE

## Files
- Created `api/services/wiki/understanding/parsers.py`
- Created `tests/backend/understanding/test_und_parsers.py` (8 tests)
- No other files edited. Task 1 modules (`files.py`, `model.py`, `textutil.py`) used as-is.

## Deviations and choices
- TDD order: the test file was written first, but it failed at collection (module missing) rather than on assertions.
- Fixture texts: the brief says to paste `OrderController.java` and `app.routes.ts` into the test module. The tests read them from `tests/fixtures/order_app/` instead (same content, no drift).
- `test.case` facts: `start` = test name line, `end` = last non-blank line of the test body. Brief does not specify the range.
- `given/when/then`: the words between the marker and the next marker (or end), joined by a space; `""` when absent. First occurrence only.
- Test parser is chosen by file suffix (`.java/.kt/.cs`, `.ts/.tsx/.js/.jsx`, `.py`, `.go`).
- pytest suite: nearest preceding `class Test*` with smaller indent than the `def`.
- `parse_angular_routes` `attrs.path` is the raw path as written (e.g. `orders/:id`); the key is `"/" + path`.
- `parse_next_routes` uses the first `app` directory in the path; route groups are kept verbatim.
- `parse_doc` ignores `#` lines inside fenced code blocks (not in the brief; avoids false headings).
- `parse_i18n` JSON: if the key line is not found (e.g. escaped key), `start=end=1` and `quote=""`. Properties: skips `#`/`!` comment lines.
- `run_parsers`: `i18n` first, then `is_test`, then `doc`; `.ts` angular and `page.*` next are both applied to a page file when relevant.

## Checks
- CRLF check: `parsers.py` and `test_und_parsers.py` both 0 `\r`.
- Smoke run of `run_parsers` on `tests/fixtures/order_app`: 15 `ui.text`, 4 `ui.route`, 3 `contract.http.provides`, 1 `doc.existing`, 1 `test.case`, no crash.

## Test output (tail)
```
tests/backend/understanding/test_und_parsers.py::test_i18n_json PASSED
... (8 tests, all PASSED)
tests/backend/understanding: 27 passed, 4 warnings in 3.42s
```
Command: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider`
