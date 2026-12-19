# Fix wave Y4 report

Status: DONE_WITH_CONCERNS

Tests:
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 703 passed (baseline before the wave: 678).
- `tests/backend/understanding/test_und_fixwave_y4.py` -> 20 passed (14 failed before the code change; the 6 that passed first are the "keep today's behaviour" cases and the extraction-prompt pin).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
- Extraction prompt hash pinned in `test_extraction_prompt_is_unchanged` (same value before and after the change). `extract.py` and `context.py` are untouched.
- CR check (`count(b'\r')`) = 0 for writer.py, engine_v2.py, page_checks.py, validate.py, llm.py, both test files.

## Files changed
- `api/services/wiki/understanding/writer.py`: continuation and cut (item 1), `fact_columns` (item 3), `page_system`, `finish_answer`, `cut_tail`, `ends_complete`, `_guarded` reworked, `_bad` removed.
- `api/services/wiki/understanding/validate.py`: `REPAIR_SYSTEM`, `_repair_answer` (repair answers go through `finish_answer`), import.
- `api/services/wiki/understanding/page_checks.py`: `_strip_kind`, `_unprefix`, `check_identifiers` calls `_unprefix` first (item 2).
- `api/services/wiki/understanding/engine_v2.py`: report key `truncated_tails`.
- `api/services/wiki/understanding/llm.py`: one entry in `STEP_ROLES`: `write.continue` -> `writer` (needed, see concerns).
- New: `tests/backend/understanding/test_und_fixwave_y4.py`.
- Changed existing test: `tests/backend/understanding/test_und_writer.py::test_retry_on_unfinished_then_ok` (see below).

## Per item

### 1. Truncated output — DONE
- Real cause: `_guarded` retried a whole unfinished answer once and then kept the retry even if it was still unfinished; nothing cut the tail, so a cut-off last sentence or row reached the page.
- Change:
  - `finish_answer` (writer.py): if `is_unfinished` (token count at the limit and the last line not closed) -> one `write.continue` call with the same system text and `CONTINUE_TEXT` + the last 1,500 characters; `_join_continuation` drops an overlapping prefix of up to 200 characters. Then, if `ends_complete` is false, `cut_tail` cuts back by code and counts `truncated_tails`.
  - Cut rule (`cut_tail`): an open fence goes whole; a table row without a closing `|` goes whole; a list item or paragraph line keeps its text up to its last sentence end (code spans masked), else goes whole; repeated until the last line is a complete unit.
  - `_guarded`: empty/unusable retry unchanged; repetition retry unchanged; the unfinished case no longer does a whole retry; the kept output always goes through `finish_answer` (item 1c).
  - Repair answers (validate.py `_repair_answer`) use the same `finish_answer` with `REPAIR_SYSTEM` (the system line of `REPAIR_PROMPT`).
  - Continuation prompt: `system + CONTINUE_TEXT + tail`; 2,000+ tokens below the 8,000 cap (test asserts `tok(prompt) <= prompt_max`).
- Tests (all seen failing first): `test_output_limit_gets_one_continuation_call`, `test_continuation_prompt_has_system_text_the_tail_and_the_cap`, `test_continuation_does_not_repeat_an_overlapping_prefix`, `test_at_most_one_continuation_and_the_rest_is_cut`, `test_unfinished_tail_is_cut_back_to_the_last_sentence`, `test_unfinished_table_row_is_removed`, `test_open_code_fence_is_removed_whole`, `test_unfinished_list_item_is_removed_and_complete_one_kept`, `test_retry_output_that_is_still_unfinished_is_cut`, `test_continuation_step_is_metered_as_a_writer_step`, `test_repair_answer_that_stops_mid_sentence_is_cut`. Pass-now guards: `test_complete_answer_is_not_cut_and_not_counted`.
- Run report: `truncated_tails` (engine_v2 report); `meter` already records `write.continue` through `STEP_ROLES`.

### 2. Leaked fact-kind prefixes — DONE
- Real cause: `check_identifiers` saw `ui.action:onConfirm` as one unknown name and removed the sentence. The fix is in the span rewrite before the check.
- Change: `page_checks.py` `_strip_kind` / `_unprefix`. A code span `<kind>:<rest>` where `<kind>` is a key of `extract.FACT_KINDS` (the model's own list, imported; not hard-coded) becomes `` `<rest>` `` only when `<rest>` passes the identifier check (`known_at`). Otherwise the span is untouched and removed as before (`table:http_endpoints` keeps today's behaviour).
- Judgment (not in the brief): the rule also strips the last segment of a kind (`action` of `ui.action`), so `ui.action:action:submit` (table row 11 of Y3) becomes `submit`. Without this, `action:submit` is not a known name and the span is still removed. Owner can overrule.
- Tests: `test_kind_prefix_is_removed_and_the_name_is_checked_and_kept` (seen failing), `test_repeated_kind_prefix_is_stripped_down_to_the_name` (seen failing), `test_kind_prefix_with_an_internal_id_only_keeps_todays_behaviour` (passes before and after), `test_prefix_that_is_not_a_fact_kind_is_not_rewritten` (passes before and after).

### 3. Fact rows as columns — DONE (changed in writer.py, not context.py)
- Real rendering (checked first): `context._row` writes `| kind:name | attrs | [cite]() |`, the kind glued to the name. `context.py` is out of scope, so `writer.fact_columns` rewrites the block-2 rows in the writer prompt only (on `ctx.blocks[2]` and on section items): `| kind | name | attrs | [cite]() |`. Only rows that start with a fact kind of the model; the `+n more` row is unchanged.
- Tests: `test_fact_rows_show_kind_and_name_in_separate_columns` (seen failing), `test_more_row_is_left_as_it_is` (passes before and after).
- Extraction cache keys: unchanged. `test_extraction_prompt_is_unchanged` pins the extraction prompt hash `142bb6a9c5784699e058d417fd83a9e2df629de6f55ba8eef22f0415b1cb5e5c` and `_cache_path` is not touched.

## Changed assertions
- `tests/backend/understanding/test_und_writer.py::test_retry_on_unfinished_then_ok`: was `issues == ["retried_unfinished"]` with a second `write.page` answer; now `issues == ["continued"]` with a `write.continue` answer. Reason: item 1a replaces the whole retry for an answer at its output limit. The `endswith("Done.\n")` check is unchanged.
- No other existing assertion changed.

## Not verified / not done
- No real model run; all checks are offline with FakeLLM. The offline slice acceptance (`tasks,goals,auth,account,en-us`) was not re-run.
- The stop reason is not returned by the LLM seam (`GeneratorLLM.__call__` returns the joined text; `ChatStreamer` is outside the allowed files). The output-limit signal is therefore the token count (`is_unfinished`). With the real client the request is sent with `max_tokens + 2048` headroom (llm.py), so the text rarely reaches `max_tokens - 16`: the continuation may almost never fire in production. The tail cut still applies.
- A Sources line that follows a cut-off paragraph is kept (the cut looks only at the last non-blank line, as in Y3).

## Needed from the other side
- `api/chat/_stream.py` / `api/services/wiki/understanding/llm.py`: return the provider's stop reason (`max_tokens`/`length`) with the text, so `finish_answer` can use it instead of the token-count guess. Not done: the stop reason would need a change in `_stream.py`, which is forbidden in this wave.

## Concerns
- `llm.py` was edited (one line, `write.continue` in `STEP_ROLES`). The brief limits the wrapper to the stop-reason case, but `role_of` raises for an unknown step, and the metering name `write.continue` is required. It is the only change there.
- The unfinished case used to trigger a whole retry; it now triggers one continuation (no whole retry). Owner may want a retry as a fallback when the continuation output is empty.
- `_last_sentence` splits at `.`, `!`, `?` followed by a space or the end of the line, outside code spans. Abbreviations such as "e.g. " can end a kept fragment early (a shorter kept sentence, not an unfinished tail).
