# Task 25 report: evaluation runner

Status: DONE_WITH_CONCERNS

## Files created

- `deepwiki-open/api/services/wiki/understanding/evaluate.py` (459 lines, LF, UTF-8 without BOM, 0 CR bytes)
- `deepwiki-open/tests/backend/understanding/test_und_evaluate.py` (4 tests, LF, no BOM)

No other file was edited. `tasks.py`, schemas, frontend, golden and fixtures are untouched. Nothing was run against a real model, no network call was made, and no `.env*` or `api/config/*.json` file was opened.

## What the module does

- `main(argv, *, llm_factory)`: parses the CLI, checks `--context-window` (below 16384 prints `context_too_small`, returns 2), runs a preflight (`Run.call("Reply with the word OK.", step="preflight")`, 60 s timeout). Any exception, timeout or empty answer prints `model not reachable (<ExceptionClass>)` to stderr and returns 2. Otherwise it runs the targets and writes `report.json`, `report.md` and `<target>_<run>.json` dumps into `--out` (default `deepwiki_root()/wikicache/experiment/<timestamp>`, PC-28). It prints the output directory and returns 0.
- Runs per target: `v1` (wrapper, PC-32), `v2_concise`, `v2_comprehensive`, `v2_g3` (writer budget 10000), `v2_no_readme`, `functional` (comprehensive). Each run gets a fresh `Run`. A failed run is recorded as `{"error": "<class>: <message>"}` and the evaluation goes on.
- The v1 wrapper calls the unchanged `generate_repo_wiki`, patches `wt._save`, `research.prompt_builder` and `wt.research_chat` for the run only, and restores them in `finally`.
- Metrics: G1 to G4 for every run that has pages, H1 and H2 on the fixture only, H3 everywhere, plus totals and wall time.

## Deviations and decisions

1. **Build order not followed.** I wrote `evaluate.py` before the test file, so the red phase (tests failing first) was not observed. The four tests were first run against the finished module and all passed. The tests are the brief's three tests plus one extra: `test_eval_v1_failure_is_reported_and_patches_restored`, which stubs `generate_repo_wiki` to fail and checks that the error is reported and the patches are restored.
2. **G4 component pages** count the published pages whose id starts with `component--`, not the frame slots. The first version counted slots and gave 8 for comprehensive. That included the i18n-only component, which gets no page (Task 18 ruling). After the fix the counts are 4 concise and 7 comprehensive, matching `frame` in the golden file.
3. **G1 `components_covered`** = components that are a page scope (from `build_frame`) or a node of the Architecture diagram. **Endpoint groups** = `/` + first two path segments of `contract.http.provides` keys, and a group counts as covered when it appears in any page content. Facts-based coverage was not used.
4. **H2** matches golden steps and exceptions in order (greedy subsequence). A step matches on type plus every key the golden step lists. An exception matches on kind plus every key the golden exception lists, including `no_data_change`. `template_share` = `templates_used / (steps + exceptions)`.
5. **H3 `calls_per_file`** = `extract` calls / `len(u.file_summaries)`. `calls_per_use_case` = `uc.phrase` calls / use cases (functional only).
6. **v1 metrics** are from wrappers. `prompt_builder` records `tok` of each prompt it builds. `research_chat` records `tok` of each streamed output. A simplified-prompt retry therefore counts as an extra prompt. G2 for v1 is `check(c, snap, set())[0]` over `parse_citations`. Grounding is not defined for v1.
7. **Report and dumps** do not contain token, provider config or `api/config` values. The dump records the CLI `--provider` and `--model` values (None when not given). Errors are truncated to 300 characters.
8. **`self` target** excludes `fixtures` on top of the configured filters. Not run.

## Concerns (not testable here)

- **v1 end to end** is not exercised. It needs the embedder and a model. Only the failure path with a stubbed `generate_repo_wiki` is tested. The `prompt_builder` patch works because `research.py` looks the name up at call time (line 303, `partial(prompt_builder, ...)`).
- **`self` target** is not run. It may be slow, and it depends on the default exclusion list (not checked for `.venv`).
- **G3 10K run** is not a stress test on the fixture. The largest `write.page` prompt is 3400 tokens, so a 10000 writer budget changes nothing there. The result is identical to the default run. The real test of the budget is on `self`.
- **Preflight** is tested only with the `Down` class and the fake model, not with a real provider error.

## Test output

```
.venv/Scripts/python -m pytest tests/backend/understanding/test_und_evaluate.py -v -p no:cacheprovider
test_eval_model_not_reachable PASSED
test_eval_fixture_with_fake PASSED
test_eval_context_too_small PASSED
test_eval_v1_failure_is_reported_and_patches_restored PASSED
4 passed, 1 warning in 3.77s

.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider
187 passed, 30 warnings in 5.92s

.venv/Scripts/python -m pytest tests/backend/services/test_wiki_task.py tests/backend/routers/test_wiki_tasks_api.py tests/backend/schemas/test_wiki.py tests/backend/services/test_wiki_content.py tests/backend/services/test_wiki_structure.py -q -p no:cacheprovider
49 passed, 2 warnings in 3.62s
```

Fixture run with the fake model (scratch output, not the real output directory): `report.json`, `report.md` and five dumps were written. Key numbers: H1 precision and recall 1.0 (1 capability), H2 step and exception accuracy 1.0 (11/11 steps, 8/8 exceptions), G1 components covered 1.0, G2 all citations valid and grounded (59 concise, 129 comprehensive), G4 component pages 4 concise and 7 comprehensive.
