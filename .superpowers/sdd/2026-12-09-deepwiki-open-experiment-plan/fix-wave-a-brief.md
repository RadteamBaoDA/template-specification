# Fix wave A — understanding and engine v2

Source of findings: `final-review-a.md` in this directory (read it fully first: each finding has file, line, evidence and a suggested fix). This brief says which findings to fix, and gives the decisions the review left open. Where this brief and the review's suggested fix differ, this brief wins.

Files you may edit: `extract.py`, `llm.py`, `rollup.py`, `brief_naming.py`, `planner.py`, `engine_v2.py`, `context.py`, `validate.py`, `frame.py`, `understand.py`, `writer.py`, `fake.py` (only if a test needs a new echo), and their tests `tests/backend/understanding/test_und_*.py`. Do not edit `fn_*.py`, `engine_functional.py`, `evaluate.py`, `run.py`, the frontend, the fixture files, the golden file, or `api/chat/_stream.py` and the other owner files named in `implementer-rules.md`. Another worker is fixing the `fn_*` side at the same time.

Every fix gets a test that fails before the fix and passes after it. Do not weaken existing assertions.

## 1. C1 — extraction output does not fit (decision by the algorithm author)

The extraction call returns functions, calls and facts with quotes, so its answer is larger than its input (about 2.4 times on the fixture). Today the chunk is sized by input only and the output cap is 1,500 tokens.

1. `Settings` gets `extract_out: int = 6000` (env `DEEPWIKI_UND_EXTRACT_OUT`). The step `extract` uses it as `max_tokens` (pass `max_tokens=settings.extract_out` from `extract.py`; other summarizer steps keep their limit). Keep the rule `out ≤ floor(0.25 × context_window)`: if `extract_out` is larger than that, use the smaller value.
2. Chunk limit for source text: `limit = min(B("summarizer") − prompt overhead, extract_out // 2)`, line tokens counted with the `NNNN| ` prefix as today. With the defaults this is 3,000 tokens of source per call.
3. A cut-off answer is handled by splitting, not by repair. An answer is cut off when its token count is at least `max_tokens − 16`, or when it does not parse and its last non-space character is not `}`. For a cut-off answer on a range of more than 40 lines: split the range in two at the block boundary nearest the middle (use `split_chunks` boundaries; plain middle line if there is none) and extract each half; at most 2 levels of splitting per original chunk. When splitting is no longer allowed, salvage: keep every complete item of the `functions` and `facts` arrays that parses from the cut-off text (extend `parse_json_lenient` or add a helper that closes the open array and object after the last complete item), mark the file `partial=True`, count it in a new stat `extract_truncated`.
   `Run.call_json` must not run its repair call for a cut-off answer in this step: give `call_json` a keyword `repair: bool = True`, and have `extract.py` call `Run.call` + its own parsing, or call `call_json(..., repair=False)` after checking for cut-off, whichever is smaller. A non-cut-off invalid answer still gets the one repair call.
4. Prompt: add the instruction that each `quote` is one line fragment of at most 80 characters copied exactly from the source, and that attributes not listed for a fact kind are omitted. Quote grounding is unchanged.
5. The whole-file summary for a chunked file still comes from the reduce call, as today.

Tests: an answer larger than the cap on a 100-line range leads to two calls on the halves and all functions of both halves are kept; a cut-off answer on a 30-line range is salvaged with `partial=True`; `M5` of the review (the chunk tests ran with a negative limit) is fixed by giving those tests a settings object whose limit is positive.

## 2. New: extraction cache on disk (GA A1 cache key)

Understanding a large repo costs thousands of calls, and two wiki types of the same repo must not pay twice.

- `Settings` gets `cache_dir: str | None` (env `DEEPWIKI_UND_CACHE_DIR`; default `None` in tests = no cache). `run.py` is not yours to edit, so make `Settings.from_env()` default it to `<adalflow root>/wikicache/understanding` (use the same root helper the project uses for its wiki cache directory; find it in `api/`), so the running service gets the cache without other changes.
- Key: sha256 of `EXTRACT_PROMPT_VERSION` (a constant in `extract.py`, start at `"1"`), the model id string, the file path, the file's `sha256`, `extract_out` and the chunk limit. The model id comes from the LLM object: add an attribute `model_id: str` to `GeneratorLLM` (provider + ":" + model as resolved) and `FakeLLM` (`"fake"`); `extract.py` reads `getattr(run.llm, "model_id", "unknown")`.
- Value: the JSON dump of the file's extraction result (the record `extract_file` returns), one file per key under `cache_dir/<first 2 hex>/<key>.json`, written to a temporary name and renamed, UTF-8.
- Read before calling the model; a file that cannot be read or parsed is treated as a miss. Never cache a result that is degraded or partial. Count `extract_cache_hits` in the stats.
- Paths are built only from the hex key, never from repo paths.

Tests: second `extract_file` with the same inputs makes no model call and returns an equal record; changing the file text or the model id misses; a degraded result is not cached; a corrupt cache file is a miss.

## 3. Review findings to fix as the review describes

- I1 (`llm.py`): the output limit and temperature must reach the model for the provider in use. Read `api/chat/_stream.py` and the client classes (read only) to see which `model_kwargs` keys each provider's streamer forwards, and set the key that provider reads (`max_tokens` for OpenAI-compatible, OpenRouter and Anthropic clients; the key the Google and Ollama paths read, if they forward one). If a provider's streamer forwards nothing, leave it and say so in the report. Never copy values from `api/config/*.json`.
- I2: one unit's failure after retries must not fail the task. Per file in `extract_all` (degraded summary, stat counted), per component and repo in `rollup.py` (code-built summary from what exists), per vote and per question in `brief_naming.py` (a missing vote; an unanswered question), pass A and pass B in `planner.py` (existing fallback). Use `asyncio.gather(..., return_exceptions=True)` or a small wrapper; log the exception class and step; count failures in the stats that reach the run report. An error that every call hits (for example the model is unreachable) must still fail the task: if the first 5 extraction calls all fail, raise.
- I3 (`engine_v2.py`, `context.py`): labels of code-generated parts are added to the allowed set, and the G2 citation counts are taken before the generated parts are inserted.
- I4 (`validate.py`): a bare `text:a-b` token is a citation only when `text` is a path in the snapshot.
- I5 (`validate.py`, `writer.py`): the writer prompt gives the H2 headings in the page language and says to keep them verbatim; a section counts as present when its heading matches the expected title after normalization (case, spaces, punctuation, accents) in the page language or in English, or, when the page has exactly the expected number of H2 headings, by position. No duplicate section may be inserted when a heading is only reworded.
- I6 (`brief_naming.py`): the scope check matches a component by its full key or by a name segment that is distinctive (at least 5 letters, not one of `app, apps, api, core, common, shared, service, services, module, modules, util, utils, lib, src, web, server, client`).
- I7 (`frame.py`): no components gives core pages only, no crash.
- I8 (`brief_naming.py`): a capability without consensus gets a fallback name from its group hint (entity name, route prefix or component key, humanized) with confidence `unknown`; resolved answers for `capability_naming` and `component_purpose` are written back with confidence `inferred`.
- I9 (`brief_naming.py`): the glossary prompt sends, per term, up to 3 identifiers that contain it and up to 2 labels or comments found next to it.
- I10 (`understand.py`): endpoints are deduplicated by method, normalized path (same normalization as the HTTP link rule, PC-8) and handler; the parser's fact wins.

Minor findings other than M5 are not part of this wave.

## Done when

- The full new suite and the regression command in `plan-head.md` pass (187 and 49 before this wave; the new tests add to the first number).
- Report to `fix-wave-a-report.md` in this directory: for each item above, what changed (file, function) and the test that covers it; anything not done and why.
