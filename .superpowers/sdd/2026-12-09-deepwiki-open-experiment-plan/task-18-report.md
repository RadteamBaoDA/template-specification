# Task 18 report: engine v2, run task, schema fields, dispatch

Status: BLOCKED on one test (`test_v2_on_fixture_concise_and_comprehensive`). Everything else in Task 18 is in place and passes. The blocking assertions cannot pass with a correct implementation of the brief, so I stopped there per rule 6 and did not edit the test or special-case the code.

## Files

Created (LF, 0 CR bytes each):
- `api/services/wiki/understanding/engine_v2.py`: `EngineResult`, `index_content`, `to_structure`, `generate_v2`, plus private helpers `_fixed_tokens`, `_write_content_page`, `_Out`, `PLACEHOLDER`.
- `api/services/wiki/understanding/run.py`: `run_understanding_task(task, *, llm=None, settings=None)`.
- `tests/backend/understanding/test_und_engine_v2.py` (3 tests, from the brief, `...` completed).
- `tests/backend/understanding/test_und_run.py` (5 tests: the 4 from the brief plus `test_dispatch_v2_goes_to_understanding`).

Edited (additive only; `git diff` shows only added lines; the working tree is CRLF because of `core.autocrlf=true`, which matches the other tracked files):
- `api/schemas/repo.py`: `from typing import Literal`; `WikiTaskRequest.engine`, `WikiTaskRequest.wiki_type`, property `depth`; `TaskStatus.UNDERSTANDING` after `INDEXING`.
- `api/schemas/wiki.py`: `WikiCacheData.engine`, `wiki_type`, `brief`, `functional_model`, `run_report` (all optional, default None).
- `api/services/wiki/tasks.py`: the dispatch block at the top of `generate_repo_wiki` only. Nothing else in the file changed.

Not touched: `fn_rules.py`, `src/utils/wikiTask.ts`, `src/app/[owner]/[repo]/page.tsx` and `tests/frontend/` (Task 19 and 24 workers), any of the six protected files, and the understanding modules from earlier tasks.

## Deviations and decisions

- `generate_v2` takes one extra optional keyword: `on_stage: Callable[[str, WikiStructureModel | None], None] | None = None`. It is called with `("determining_structure", None)` after `understand`, and with `("generating", structure)` after planning. `run.py` needs it to set `DETERMINING_STRUCTURE` and `task.wiki_structure` before writing, as the brief asks. The brief's signature had no such hook.
- `report` has one extra key, `"plan"` (planner issues such as `planner_fallback`). It is additive.
- Index pages (`doc_type == "index"`) are built by `index_content` and are not post-processed (they carry no citations).
- A page becomes the placeholder `Error generating content: <reason>` (the v1 text) when:
  - the writer returns empty output (reason `empty_output`);
  - `validate_page` reports `failed` (no valid citation left after the repair round; reason `validation_failed`);
  - anything raises (reason = `str(e)`, falling back to the exception class name). Issue list = the reason.
  The wiki still completes. `report["failed"]` lists these keys.
- `write_missing` passed to `validate_page` is `lambda sec: write_section(run, page, ctx, digest, depth, sec)`, as the brief says.
- Fixed tokens for `assemble` = `tok(SYSTEM_PAGE formatted + page line + outline)`, using the same `DEPTH_LIMITS` and `language_name` as the writer.
- `run.py` raises `NotImplementedError("functional")` for `wiki_type == "functional"`, which ends the task as FAILED with that error until Task 23.
- `run.py` sets the settings language from the request (`dataclasses.replace(base, language=r.language)`), so an explicit `Settings` passed in is overridden on language only.
- `test_dispatch_v1_untouched` was completed as: patch `run_understanding_task` with a marker, patch `repo_index_exist` to True and `_determine_structure` to raise `"v1 reached"`. It asserts the marker is not called and the task is FAILED with that error.

## Blocking test: `test_v2_on_fixture_concise_and_comprehensive`

Two assertions fail for the comprehensive depth. The concise depth passes every assertion.

1. `assert len(comp) == n_comp == GOLDEN["frame"]["comprehensive_component_pages"]`: the result is 7, the golden says 8.
   - `build_frame` does produce 8 component slots (verified).
   - `planner.post()` then drops `component--ui-assets-i18n`. It has no code or config candidate files and no facts for its outline, so the GA rule "drop non-required pages with no files and no facts" (GA App. A, line 215; `planner.py` line 333) removes it.
   - This is a spec conflict between the golden and GA, not an engine bug. The decision belongs to the controller: change the golden to 7, or change the rule so an i18n-only component keeps a page. I did not change either.

2. Once the count line is skipped (checked with a scratch script), the same test would fail on `not res.report["failed"]`. Three comprehensive pages publish the validation placeholder:
   - `component--ui-app`: one file, no facts, no symbols. Its context shows only a file summary (block 3) and that summary's label is never shown in the prompt, so the writer has nothing it can cite.
   - `component--backend-db-migration`: facts only as block 2 table rows (`[label]()`). The echo fake in `fake.py` cites only `<source label=...>` labels, so it writes no citation. A real model could cite the table rows, so this part is a fake limitation.
   - `component--backend-security`: failed too; not traced individually.
   - The first gap is real for a real model as well: `context.py` block 3 lists summaries without a citable label, so summary-only pages cannot be cited. This needs a decision in `context.py` (Task 14), for example showing the summary sources. I did not change it.

Output of the trace (scratch scripts, not kept in the repo): concise: 4 component pages, `graph TD` and the POST endpoint row present in `architecture`, citations 59/59 valid, no failed pages, sections None, all page ids match the structure. Comprehensive: 5 section entries, architecture checks pass, 93/93 citations valid, 3 placeholder pages as above.

Noise, not a failure: with the echo fake, most concise pages record `retried_repetition` and `repetition` in `issues`. The echo repeats the same sentence across sections, and the guard flags it after the retry. Content is kept.

## Test output

```
.venv/Scripts/python -m pytest tests/backend/understanding/test_und_engine_v2.py -q -p no:cacheprovider
F..   (1 failed: test_v2_on_fixture_concise_and_comprehensive; 2 passed)

.venv/Scripts/python -m pytest tests/backend/understanding/test_und_run.py -q -p no:cacheprovider
5 passed, 3 warnings

.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider
FAILED tests/backend/understanding/test_und_engine_v2.py::test_v2_on_fixture_concise_and_comprehensive
1 failed, 155 passed, 25 warnings

regression: .venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider
49 passed, 2 warnings
```

Baseline before this task: understanding suite 142 passed, regression 49 passed.

## Open for the controller

1. Golden `comprehensive_component_pages` 8 vs GA line 215 (7). Pick one.
2. Summary-only pages have no citable label in the writer context (`context.py` block 3; affects `component--ui-app`, probably also `component--backend-security`). Real-model impact, not just the fake. Decide whether to fix `context.py` or accept the placeholder.
