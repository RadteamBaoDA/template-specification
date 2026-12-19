# Task 23 report: functional pages, leak check, functional engine, task wiring

Status: DONE_WITH_CONCERNS (deviations below; all tests green)

## Files
Created:
- `api/services/wiki/understanding/fn_pages.py`: page shells and builders (overview, feature, use case, rules, lifecycle, tests, open questions), evidence rule (`llm_part`), leak check (`find_leaks`, `fix_leaks`), citation check and rendering (`check_citations`, `render_citations`), `PageBuilder`.
- `api/services/wiki/understanding/engine_functional.py`: `generate_functional` and `FunctionalResult` (EngineResult plus `functional_model`).
- `tests/backend/understanding/test_und_fn_pages.py`: 5 tests (leak repaired or replaced, find leaks, evidence rule drops unreferenced sentences, render citations, scenario titles follow language).
- `tests/backend/understanding/test_und_engine_functional.py`: 4 tests (fixture end to end comprehensive, concise has no use case pages, failed page placeholder, run task saves functional cache).

Edited:
- `api/services/wiki/understanding/run.py`: removed the `NotImplementedError("functional")` raise; functional branch calls `generate_functional`, v2 branch unchanged; cache saved with `engine="functional"` and `functional_model` for functional runs.
- `api/services/wiki/understanding/fake.py`: added only `ECHO["fn.page"]`.
- `api/services/wiki/understanding/fn_phrase.py`: added scenario templates in en and vi (see deviation 1).
- `api/services/wiki/understanding/fn_matrix.py`: `build_scenarios` takes titles, given and expected texts from the `fn_phrase` templates (`_tpl`, en fallback); words for coverage unchanged.

Not touched: `tests/fixtures/*` (golden, extraction, order_app/), `api/services/wiki/tasks.py`, `api/schemas/*`, frontend, the six user-modified files.

## Deviations from the brief
1. Scenario templates added (both en and vi, the brief allowed this): `ts_title_main`, `ts_title_exception`, `ts_title_boundary`, `ts_title_role`, `ts_title_state`, `ts_given_main`, `ts_given_field`, `ts_given_rule`, `ts_expect_main`, `ts_expect_exception`, `ts_expect_outcome`, `ts_expect_boundary`, `ts_expect_role`, `ts_expect_state`. The existing `ts_*` keys are reused for given texts.
2. `FnPage` has one extra defaulted field `stats` (`{"fixed", "replaced"}` leak counters, set by `fix_leaks`). The brief's constructor calls still work.
3. The citation check uses as allowed labels the labels of all facts in the files the page cites, not a per-page evidence set. Invalid line ranges and ungrounded ranges are still removed.
4. Fixed headings and fixed sentences are English even for `vi` (the brief's test expects "Coverage is estimated from test names."). Model text and templates follow the wiki language.
5. Structure sections: only non-empty sections of `FN_SECTIONS` are listed, numbered `section-<n>`.
6. Use case pages in comprehensive: command use cases ordered by step count, kept up to `max_use_case_pages` and the `functional_max_pages` budget; the rest are rendered as H3 sections of their feature page. Concise has no use case pages.
7. Query use cases are not sent to the model (templates only); only command use cases go through `phrase_use_case`.
8. Use cases or rules without a capability code go to a pseudo capability `GEN` ("General functions"), with keys `fn-feature--cap-gen` and `fn-rules--cap-gen`. Not triggered by the fixture.
9. `render_citations` writes `[evidence](<url>)` as specified, so line anchors are dropped; local repos get the bare path.
10. The repair call in `fix_leaks` also fixed a real bug found during testing: a repaired section dropped its trailing blank line (sections now keep their original trailing whitespace).
11. `fn_matrix` imports the private `_tpl` from `fn_phrase` (same package).
12. My evidence test checks list items and numbered steps as well as prose (stricter than the brief's helper), and it passes.

## Test output
- `tests/backend/understanding/test_und_fn_pages.py` + `test_und_engine_functional.py` + `test_und_fn_matrix.py`: 12 passed.
- Full new suite `tests/backend/understanding`: `183 passed, 30 warnings` (174 before + 9 new).
- Regression (5 files): `49 passed, 2 warnings`.
- CRLF count 0 and no BOM on all created and edited files.
- Grep of new code for fixture names (`order_app`, `Order`, `approve`, `OrderService`, roles): no matches.

## Concerns
- Everything was exercised with the echo fake LLM only; real model output for `fn.page`, `uc.phrase` and `rule.phrase` is not covered, so sentence quality and the removal rate of ungrounded sentences are unmeasured.
- Fixture report: `leaks_replaced` 0, `removed_sentences` 0, `failed` empty; 8 pages comprehensive, 6 concise.
