# Task 6 report: roll-up summaries with reduce

Status: DONE_WITH_CONCERNS (concerns are interpretation choices and one shared-state issue, below)

## Files
- Created `api/services/wiki/understanding/rollup.py`: `reduce`, `merge_by_code`, `summarize_components`, `summarize_repo`, `_cut`.
- Edited `api/services/wiki/understanding/fake.py`: added `import json`, `import re`, `_echo_component`, and `ECHO["rollup.component"]`, `ECHO["rollup.repo"]`. The existing `preflight` entry is kept. No other entries were touched.
- Created `tests/backend/understanding/test_und_rollup.py` (6 tests, as in the brief; the `...` bodies are completed).
- No CRLF in any of the three files (checked: 0).

## Deviations and interpretations
1. `ECHO["rollup.component"]` returns a `"key"` field. The brief's JSON omits it, but `ComponentSummary.key` is required, so without it the echo cannot validate and every echo call would degrade.
2. `summarize_components` passes `u.files` (dict of `FileMeta`) as the `Snapshot` argument of `component_edges`. It only uses `.component` and membership, so it works at runtime; the annotation says `Snapshot`. No change to `graph.py`.
3. Cross-component edges shown in a component's prompt: the top 10 edges that touch that component (in or out), not every edge in the repo.
4. `sources`: union of the children's sources in ranked order (named in `key_files` first, then file fan-in desc, then path), cut to 20 after the union.
5. `summarize_components` sets `key` to the component key and filters `key_files` to item paths (≤ 10). `depends_on` is filtered to `u.components`.
6. `fan_in` per file = sum of the function fan-in (`fan_in(u.edges)`) over the functions in that file.
7. `reduce` returns None when every group call fails; `merge_by_code` is only called with a non-empty list.
8. `_cut` for README: cuts to 8 chars per token, then shrinks 10% steps until within 2000 tokens (ponytail comment marks the ceiling).

## Test output
- `tests/backend/understanding/test_und_rollup.py`: 6 passed.
- Full suite excluding `test_und_extract.py`: 48 passed.
- Full suite as written: collection error in `tests/backend/understanding/test_und_extract.py` (another worker's file, Task 4, in progress). Not mine; my file is unaffected.
