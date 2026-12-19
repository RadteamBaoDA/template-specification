# Task 5 report: graph module

Status: DONE

## Files
- Created `api/services/wiki/understanding/graph.py` (UTF-8, LF, 0 CR bytes).
- Created `tests/backend/understanding/test_und_graph.py` (8 tests, 0 CR bytes).
- No earlier module changed. Task 1 modules (`model.py`, `textutil.py`, `files.py`) used as-is.

## Test results
- `tests/backend/understanding/test_und_graph.py`: 8 passed.
- Full new suite `tests/backend/understanding -q`: 35 passed (includes other workers' files). Warnings come from `test_und_llm.py` (not this task).

## Public functions (names and signatures as in the brief)
`bind_templates(facts, snap)`, `resolve_calls(functions) -> (edges, stats)`, `norm_http_path(path)`, `link_http(facts, functions)`, `fan_in(edges)`, `resolve_test_targets(facts, functions)`, `resolve_action_handler(fact, functions)`, `find_entries(facts, functions, edges, max_depth=6)`, `reach(start, edges, max_depth=6)`, `build_components(snap, functions, facts, fanin)`, `component_edges(edges, functions, snap)`.

## Decisions where the brief was open
- Call stats: `calls_exact`, `calls_inferred`, `calls_ambiguous`, `calls_unknown` are always present (0 when unused). Self-calls are skipped and not counted.
- Rule 1 (receiver is a class): if several classes match the receiver and define the method, the same-file one wins; otherwise the call is `ambiguous` and does not fall through to rules 2/3. A receiver that matches no class falls through.
- Rule 2 (same file): more than one same-file match is `ambiguous`.
- `resolve_test_targets` uses only rules 1 and 3, as the brief says. Ambiguous calls get no target.
- `link_http` edge `line` = consumer fact `start`. `find_entries` uses this to decide whether a consumed contract has an outgoing link (so unlinked consumers count as effects).
- `link_http` skips a provider whose handler function cannot be found (no edge). Such a provider stays an `endpoint` entry with `handler = attrs.handler` and empty reach.
- Suffix match for HTTP paths requires the provider path to start with `/` (avoids `/orders` matching `/myorders`).
- `write` (FA §0): true when a reached `data.effect` has op create/update/delete, or a `notify.send` / `messaging.producer` is reached, or an unlinked consumed contract has a non-GET method. A linked non-GET consumer is not itself a write effect; its downstream effects are.
- Entity weight: `data.effect` with write op = 2, other ops = 1 (max per entity).
- `bind_templates` binds a screen only when its template file is present in `snap`. The `ui.text` role=title rule is covered by the general "every fact in the template file gets `attrs.screen`" rule, so no separate branch.
- `ui.action` / `ui.field` / `auth.permission` (layer ui) / `ui.enable_condition` rewrites follow PC-7. The action handler is read from `attrs.handler` (fallback: key suffix).
- `build_components`: `unit` = key before the first `/`; `loc` = sum of `len(lines)`; `fan_in` and `fact_count` by file path.

## Tests
- Brief test bodies were completed from their comments and assertions. No assertion was changed.
- Added `test_fan_in_and_component_edges` (brief has no test for `fan_in` or `component_edges`).
- Test helper `F()` takes the file as `file` (not `path`), because fact attrs use the key `path` in one test.

## Known ceiling
- `find_entries` scans all facts for each entry (O(entries x facts)). Marked with a `ponytail:` comment; index by `fn` if large repos are slow.
