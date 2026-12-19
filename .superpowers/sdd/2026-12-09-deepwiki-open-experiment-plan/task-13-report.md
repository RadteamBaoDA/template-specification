# Task 13 report: planner (pass A, pass B, post-processing, fallback)

Status: DONE_WITH_CONCERNS (deviations below, all small)

## Files

- Created `api/services/wiki/understanding/planner.py`
  - Schemas `ASlot`, `ATopic`, `PassA`, `BPage`, `PassB`.
  - `slot_row`, `pass_a` (one batch, or per-section batches with chunking when over `B("planner")`), `pass_b`, `related_by_code`, `post`, `fallback`, `plan_wiki`.
  - Model calls only through `Run.call_json` (steps `plan.A`, `plan.B`).
- Edited `api/services/wiki/understanding/fake.py`: added only `ECHO["plan.A"]` and `ECHO["plan.B"]` (plus their two helper functions). Other entries untouched.
- Created `tests/backend/understanding/test_und_planner.py`: the seven tests from the brief, with the `...` bodies completed.
- No changes to earlier modules (`model.py`, `llm.py`, `frame.py`, `textutil.py`, `graph.py`).

## Deviations from the brief and why

1. `fallback(slots, u)` takes an extra keyword `lang: str = "en"`. The signature has no settings, and titles need the language. `plan_wiki` passes `run.settings.language`.
2. Pass A and pass B prompts add one short line with the expected JSON shape (`_OUT_A`, `_OUT_B`). The GA §6.1 skeleton does not say what the model must return, and the call's repair message is the only other place the schema appears. The `<slots>` block also groups rows under a `[Section]` header line, which is how the section header is repeated in chunked batches.
3. Fallback importance bands apply only to non-required pages. Required pages keep `medium`. The brief's test expects `[high, medium, low]` for the three component pages, which the ranking over all pages would not give.
4. Topic key collisions get a `-2`, `-3` suffix (`topic--Auth-2`), and duplicate titles get ` (2)`. Both were needed to keep keys unique. A topic with an empty title or no known components is dropped.
5. Topic pages have no facts (their outline has no `uses`), only candidate files and symbols. Index pages have an empty purpose.
6. `post` returns an empty issues list. Only `plan_wiki` adds `planner_fallback`.
7. `pass_a` returns `PassA()` without a call when there are no slots. `pass_b` keeps the code selection for any page the answer does not mention.
8. The test module builds its own small `make_u` fixture. The brief's `u` and `run_with` were undefined, and `fixture_llm.py` is not in the repo yet (Task 11).
9. `planner.py` imports the private helper `_source_files` from `frame.py`.

## Checks

- Each brief test was run after its implementation. All seven pass.
- An ad hoc check (not saved) confirmed that duplicate topic titles get `topic--Auth-2` / `Auth (2)` and that `build_frame` output is not mutated by `plan_wiki`.
- CR count is 0 and there is no BOM for `planner.py`, `fake.py` and the test file.

## Test output tail

```
tests/backend/understanding/test_und_planner.py::test_pass_a_unknown_names_dropped PASSED
tests/backend/understanding/test_und_planner.py::test_required_reinserted_and_numbered PASSED
tests/backend/understanding/test_und_planner.py::test_pass_a_invalid_gives_fallback PASSED
tests/backend/understanding/test_und_planner.py::test_pass_b_files_filtered PASSED
tests/backend/understanding/test_und_planner.py::test_concise_has_no_topics_and_no_index PASSED
tests/backend/understanding/test_und_planner.py::test_comprehensive_index_pages PASSED
tests/backend/understanding/test_und_planner.py::test_max_pages PASSED
======================== 7 passed, 1 warning in 3.84s =========================

Full suite: tests/backend/understanding -> 101 passed, 7 warnings
(warnings come from test_und_llm.py, not from this task)
```
