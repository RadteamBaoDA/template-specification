# Fix wave A report

Full new suite at the end: 228 passed, 2 failed. Both failures are in `test_und_fn_pages.py` (other worker's, in progress). Regression: 49 passed.

Note: the sandbox shell alters backslashes in heredoc Python; source files were checked for control characters (none) after the fact.

## C1 extraction output (extract.py, llm.py)
- `Settings.extract_out=6000` (env `DEEPWIKI_UND_EXTRACT_OUT`), `extract_max_out()` = min with floor(0.25*window); `extract` passes `max_tokens=extract_max_out()`.
- Chunk limit = min(B(summarizer) - prompt overhead, extract_out // 2), floored at 100 tokens (guard for M5).
- `_extract_range`: cut-off answer (tokens >= max-16, or unparseable and last char not `}`) on a range > 40 lines splits at the block boundary nearest the middle (max 2 levels); otherwise `salvage_truncated` keeps complete items of functions/facts, file `partial=True`, stat `extract_truncated`. No repair call for cut-off answers. `Run.parse_json(..., repair=)` and `call_json(..., repair=True)` added.
- Prompt: quote one line fragment <= 80 chars; unlisted attributes omitted.
- Tests (test_und_extract.py): split on 100-line range keeps both halves and makes no repair call; salvage on 30 lines; `salvage_truncated`; chunk tests now use `Settings(extract_out=...)` with positive limit (M5).
- Existing `file_max_tokens` is no longer part of the chunk limit (the brief's formula).

## Extraction cache (extract.py, llm.py, fake.py)
- `Settings.cache_dir` (env `DEEPWIKI_UND_CACHE_DIR`; `from_env()` defaults to `<deepwiki_root()>/wikicache/understanding`, empty env = off; tests default None).
- Key sha256(EXTRACT_PROMPT_VERSION, model_id, path, file sha256, extract_out, limit); `<cache_dir>/<2 hex>/<key>.json`, tmp + `os.replace`. `GeneratorLLM.model_id` = provider:model, `FakeLLM.model_id="fake"`. Degraded or partial results never cached; corrupt file = miss; stat `extract_cache_hits` (a hit reports extract_calls=0).
- Tests: second call no model call and equal record; changed sha / model id miss; degraded not cached; corrupt file miss.

## I1 llm.py
- `GeneratorLLM` now always sets `temperature` and `max_tokens` in the config. Reading `api/chat/_stream.py`: only `AnthropicChatStreamer` reads `max_tokens`; the OpenAI-compatible (openai, azure, litellm), OpenRouter, Google, Ollama, Bedrock and DashScope streamers forward no output limit at all (fixing that needs a change in `_stream.py`, not ours). Temperature is forwarded by all except Google/Bedrock-less paths as before. The old test asserting max_tokens absent was changed.

## I2 unit failures
- `Run.gather(step, coros)` (return_exceptions, logs class + step, counts in `run.failures`); used in rollup reduce/component, brief_naming (votes), planner pass A and B. extract: per range degraded + `extract_failed`; component and repo roll-up code-built/degraded; per question skipped; `resolve` question try/except. `extract_all` raises (and cancels the rest) when the first 5 extraction calls all failed. Failures reach `u.stats["failed_<step>"]` and `report["failures"]`.
- Tests: test_und_fixwave_a.py `test_unit_failures_do_not_fail_stage1`, `test_one_failed_extraction_degrades_one_file`, `test_i2_planner_failures_fall_back`, extract tests for 5-failure abort.

## I3 (engine_v2.py, validate.py)
- Labels of rendered generated parts are added to `ctx.allowed`; raw counts taken on the writer's text before insert; final counts minus the parts' citations. `count_citations` exported. Test `test_i3_...`.

## I4 validate.py
- `parse_citations(md, snap=None)`: with snap a bare token counts only when its path is in the snapshot (callers inside validate.py pass snap; fn_pages/evaluate calls unchanged). Test `test_i4_...`.

## I5 validate.py, writer.py
- `missing_sections`: normalized match (case, spaces, punctuation, accents, đ), containment (>= 4 chars), or by position when H2 count equals the outline length. Writer system prompt asks for one H2 per outline entry in the page language, in order. No translated-title table was built: other-language headings are matched by position. Test `test_i5_...`.

## I6 brief_naming.py
- Scope check matches full component key, or a segment of >= 5 letters not in `SCOPE_GENERIC_NAMES` (the brief's list plus: components models controllers entities domain config helpers types pages views). Test `test_i6_...`.

## I7 frame.py: `rank_components` returns [] for no components. Test `test_i7_...` (also ran generate_v2 on a README-only repo: no crash).

## I8 brief_naming.py
- `_fallback_name` (entity, route prefix last segment, else most common handler component; humanized), confidence `unknown`. `_apply_answer` writes resolved `capability_naming` (name, `inferred`) and `component_purpose` (into a missing/degraded/empty summary only). Test `test_i8_...`.

## I9 brief_naming.py: `_term_block` sends up to 3 identifiers (with path:line) and 2 non-identifier labels per term. Test `test_i9_...`.

## I10 understand.py: `_same_endpoint` dedups model endpoints against parser ones by (method, normalized path, handler name), also when only the class-level prefix is missing in the same file. Test `test_i10`.

## Not done / concerns
- Streamers other than Anthropic ignore max_tokens (see I1).
- Cache default dir applies only through `Settings.from_env()` (the running service); the cached stats of a hit keep kept-counts of the first run.
