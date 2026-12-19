# Fix wave D report

Status: DONE_WITH_CONCERNS. Full suite 296 passed; regression 49 passed. Golden file and fixture untouched and passing.

## Rules
- D1.1 `graph.complete_provider_paths` (+ `_file_prefix`), called in `understand.understand` before endpoint de-duplication. Original in `attrs["path_raw"]`; fact key is rewritten when it was `METHOD <raw path>`. Extension (author may overrule): a path whose first segment equals the prefix's first segment (for example an absolute `/api/...` path) is not prefixed, to avoid doubling in files with several routers.
- D1.2 `graph.link_http`: equal normalized path = exact; suffix only with 2+ literal segments and exactly one match; parameter-only provider paths never link. Real data: getGoal -> get_goal only, getTask -> get_task only (offline link edges checked).
- D2.1 `graph.resolve_action_handler`: same file only; `a.b` matches a unique qualified name ending `.b`; fallback to a unique function elsewhere only for template `.html`.
- D2.2 `graph.find_entries`: ui.action with no handler or no effect/link in reach is not an entry.
- D2.3 `graph.find_entries` (client-call entries, id `ui_action:call:<METHOD> <normpath>`), `graph.back_walk`, `graph.call_screen_fn`; trigger by `fn_usecases._call_trigger` (recomputed from the entry, no new model field); note "trigger not found in code"; confidence inferred unless the path from the screen is exact.
- D2.4 write = data.effect write, state transition, notify/message, non-GET client call (linked or not). Applied to all entry kinds; golden unchanged.
- D2.5 endpoint entries unchanged.
- D2.6 `fn_usecases._title`: never empty (trigger label, top business label, name words + entity business name, `METHOD path` for endpoints). Also: query use cases of entries without a screen are grouped by entry id (they were all merged under screen "").
- D2.7 checked, rule unchanged: see concerns.
- D3 `fn_phrase`: `_ask`, `normalize_phrase`, `normalize_rules`, literal skeleton as last prompt line for `uc.phrase` and `rule.phrase`. Step lock and slot check unchanged. First answers (distinct prompts of the trace) passing without repair, before -> after: rule.phrase 2/8 -> 6/8; uc.phrase 7/17 -> 9/17 (8 uc answers are empty strings, 2 rule answers are cut inside the first sentence: nothing to salvage).

## Tests
`tests/backend/understanding/test_und_fixwave_d.py` (26 cases... see file): D1 real shapes, D2 entries/screens/titles, D3 shapes.
