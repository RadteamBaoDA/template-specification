# Fix wave C report

Status: DONE_WITH_CONCERNS. Full suite: 278 passed (253 + 25 new). Regression: 49 passed.

## General rule (trace first answers, valid without repair)
| step | first answers | before | after |
|---|---|---|---|
| summarize.reduce | 2 | 0 | 2 (1 cut by output limit, 1 key_symbols as strings) |
| rollup.component | 6 | 0 | 6 (all cut by output limit, no key) |
| rollup.repo | 1 | 0 | 1 (notes was a list) |
| plan.A | 1 | 0 | 1 (importance "required") |
| plan.B | 1 | 1 | 1 (valid before: no repair call in the trace) |

Mechanism, built once in `model.py` (`obj_list`, `str_list`, `Text`, `StrList`, `Level`: string -> object with its main field, single item -> list, list cut to limit, enum mapped required/critical/core/essential/must/mandatory/primary -> high, low -> low, else medium, list -> joined text) and `llm.py` (`parse_json_truncated`, used by `Run.parse_json` for every step except `extract`, which splits a cut-off range itself). Skeleton line at the end of every JSON prompt: summarize.reduce, rollup.component/repo, plan.A/B, brief.capability/entity/purpose/glossary/question. Extraction prompt and EXTRACT_PROMPT_VERSION untouched. `key` of ComponentSummary now defaults to "" (code fills it). uc.phrase/rule.phrase (fn_*) not touched.

## Items
- RR1 fixed: `extract.py` SummaryOnly/Extraction tolerant, skeleton in `_summary_only_prompt`.
- RR2 fixed: `rollup.py` skeletons (reduce gets a `tail`), `ComponentSummary.key` optional. Causes in trace: rollup.component answers were cut at the output limit (no parse), rollup.repo `notes` was a list, plan.A `importance: "required"`; plan.B was valid in the trace.
- RR3 fixed: `brief_naming._entry_line`, identical lines listed once. Existing assertion changed: `test_und_brief_naming.py::test_capability_items_order_and_exact` (two entries with the same label, handler and screen are now one line E1, entity is E2, text now carries handler and screen).
- RR4 fixed: `_component_excerpts` returns the function lines (label `path:start-end`, 40 lines max); `resolve_unknowns` drops the last excerpts until the prompt fits the summarizer budget.
- RR5 fixed: `writer.clean_section/clean_page`, section prompt rewritten, `validate.dedupe_sections` called in `engine_v2` after `insert`, before validation. Author's call: a single heading that is neither the page title nor another outline title is accepted as the reworded heading of the requested section (translated pages); more than one non-matching heading is unusable.
- RR6 fixed: `validate.PATH` accepts `(group)` segments; bare form unchanged.
- RR7 fixed: `writer._guarded` retries once an empty or unusable answer with max_tokens doubled, capped at the writer limit (Settings.out("writer")); still empty: section left out, issues `empty_output` (empty) / `unusable_output`; first-try failures add `retried_empty`/`retried_unusable`. Applies to page mode too. Read-only finding: `AnthropicChatStreamer.respond_stream` yields only `text_delta`; thinking deltas are dropped and the code sends no `thinking` parameter. By Anthropic API rule thinking tokens count against `max_tokens`; the many first answers cut at 600-700 tokens under a 1500 limit suggest the model thinks by default (unverified: the trace has no usage data).
- RR8 fixed: `tasks.py` dispatch block wrapped in try (import + run), logs traceback, sets FAILED and error. File kept CRLF as in the working tree. Test: `test_import_error_of_understanding_package_fails_the_task`.

## Tests
`tests/backend/understanding/test_und_fixwave_c.py` (25 tests; real answers shortened).
