# Task 12 report: frame of slots and page budget (A3, A4)

Status: DONE

## Files
- Created `api/services/wiki/understanding/frame.py`
- Created `tests/backend/understanding/test_und_frame.py` (8 tests, bodies completed from the brief; assertions unchanged)
- No other files edited. `model.py` was not changed (Task 12 adds no records there).

## Deviations and calls (not fixed by the brief)
- `required` is `True` for core slots and `False` for `component` and `other` slots (sort: required first, then rank).
- `Slot.title` holds the English title (`TITLES["en"]`); the planner localizes with `TITLES[lang]`. For component slots the title is the component key.
- `cand_files` / `cand_symbols` and membership of a component or scope use `u.files[path].component` (FileMeta), not `Component.files`. Candidate files are `kind in (code, config)`, not test, not skipped.
- `fan-in` per function is computed with `graph.fan_in(u.edges)`.
- `other` grouping: parent = key without its last `/` segment; a key with no `/` uses the key itself as parent.
- The glossary slot is never created (equivalent to the brief's removal step); it still counts in the core for the budget arithmetic.
- `other` comprehensive outline equals the component concise outline (brief table shows no additions).
- `OUTLINES` for `configuration` exists for comprehensive only, as the brief says.

## Test output tail
```
tests/backend/understanding/test_und_frame.py::test_ranking_and_budget PASSED
tests/backend/understanding/test_und_frame.py::test_worked_example_concise PASSED
tests/backend/understanding/test_und_frame.py::test_worked_example_comprehensive PASSED
tests/backend/understanding/test_und_frame.py::test_other_components_grouping PASSED
tests/backend/understanding/test_und_frame.py::test_outline_limits PASSED
tests/backend/understanding/test_und_frame.py::test_no_entries_drops_key_flows PASSED
tests/backend/understanding/test_und_frame.py::test_cand_lists_capped PASSED
tests/backend/understanding/test_und_frame.py::test_slot_key_sanitizes PASSED
8 passed, 1 warning in 2.85s

Full suite (tests/backend/understanding): 72 passed, 14 warnings in 3.11s
CRLF count frame.py = 0, test_und_frame.py = 0; no BOM in frame.py.
```
