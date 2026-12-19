# Task 15 report: code-generated parts (A8)

Status: DONE

## Files
- Created `api/services/wiki/understanding/generated.py`: `GENERATED_DESC`, `component_diagram`, `endpoint_table`, `render_parts`, `insert`.
- Created `tests/backend/understanding/test_und_generated.py`: 7 tests (exact diagram, determinism, >30 grouping, edge cap of 60 on 100 edges, endpoint table, render_parts, insert).
- No earlier module was edited. Consumes `component_edges` from `graph.py` and `Understanding`, `Fact.label` from `model.py`.

## Decisions and deviations
- `component_diagram` returns `""` when there are no components (brief silent; keeps "empty parts left out" consistent).
- Edge cap (60) applies in both modes. Printed edges are sorted by node id as strings, so `c10` sorts before `c2`. Deterministic, but not numeric order.
- `insert`: marker replacement uses `str.replace` (all occurrences). Unknown `gen:` markers removed together with one following newline, so `C.\n<!-- gen:x -->\n\nT1` becomes `C.\n\nT1`.
- `render_parts` skips unknown ids silently.
- Test module has no `pytestmark`: it has no async tests, so the asyncio mark is not needed.
- Tests for the edge cap and the unit-grouping case were added beyond the brief (the brief's 4-unit case never reaches the 60 cap).

## Test output
- `tests/backend/understanding/test_und_generated.py`: `7 passed, 1 warning in 4.15s`
- Full new suite excluding `test_und_frame.py`: `64 passed, 7 warnings in 3.62s`
- `test_und_frame.py` (another worker, Task 12) fails at collection with `Interrupted: 1 error during collection`. Not mine; the full suite cannot run with it present.
- CRLF check: both new files print 0.
