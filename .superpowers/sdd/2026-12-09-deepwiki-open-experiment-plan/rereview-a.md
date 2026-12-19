# Re-review of fix wave A

Reviewer: Opus, read-only. Scope: the items in `fix-wave-a-report.md` (C1, cache, I1-I10, M5). Suite at review time: `tests/backend/understanding` 232 passed. Throwaway scripts: `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/rereview-a/` (`c1.py`, `sim2.py`, `i6.py`).

"Ran" = confirmed by running code; "read" = inferred from reading.

Note: `llm.py` and `test_und_llm.py` changed while this review ran (19:08). The earlier wave code always sent `temperature`; the current code sends it only when the provider config has the key, with a comment citing a 400 from the first real run. Findings below are on the current files.

**Verdict: defects remain** (0 Critical, 6 Important, 5 Minor).

## Important

### R1. A cut-off answer that ends in `}` is not seen as cut off. It goes to repair, which only sees the first 4,000 characters, and the result can be cached as complete (C1)
- File: `extract.py:283-289` (`_is_cut_off`), `:321`, `llm.py:235-239`.
- How I know: ran (`c1.py`, `sim2.py` case C). A JSON answer cut right after an item's closing brace (`... "subjects": ["a"]}`) gives `cutoff=False` in both compact and indented form. On a 60-line file the code then made an `extract.repair` call and did not split. The fake repeated the same text, so the file came out degraded with 0 of 30 functions. A real repair model, which sees only `text[:4000]` (about 1,000 tokens of a 6,000-token answer), returns valid JSON for the first part. That result is accepted as a complete extraction, is not `partial`, and is written to the cache.
- Why the token test does not catch it: `out_tokens` is the cl100k count of the visible text. The provider counts `max_tokens` in its own tokenizer, and on models that think by default the thinking tokens also count. So the visible text of a cut-off answer is usually well below `max_tokens − 16`. That leaves the structural check, and it has this gap. Whether thinking is on for the run's model is not verified (see "Could not verify").
- Smallest fix: treat an answer as cut off when it does not parse and the brackets outside strings are not balanced at the end (count `{[` against `}]` and skip string contents). Keep the `}` test only as a shortcut. Optionally, mark a repaired answer `partial` when `len(text) > 4000`.

### R2. A chunk that failed (transport error, or invalid JSON after repair) does not mark the file partial, so a multi-chunk file with a missing chunk is cached as complete
- File: `extract.py:307-311` and `321-322` return `[]`. `extract_file:386-396` sets `partial` only from `extract_truncated`. `_cache_write:349` skips only `degraded`/`partial`.
- How I know: ran (`sim2.py`, and a first run of case A). On an 800-line file, the chunks 211-440, 421-650 and 631-800 raise `ConnectionError`, chunk 1 succeeds. Result: `partial False degraded False extract_failed 3`, and 1 cache file written. Same with chunks that answer invalid JSON (case B: cached). On the real run, rate-limit errors are likely: 4 parallel calls with 6,000-token outputs, client backoff of 5 s at most, and Run retries with no delay (M16). The cache then serves the hole on every later run.
- Smallest fix: in `_extract_range`, count every range that ends with no result (`stats["extract_failed"]` or a new `extract_empty`). In `extract_file`, set `partial = True` when that count is above 0. `_cache_write` already skips partial files.

### R3. A transport error on the `extract.repair` call still fails the whole task (I2 not closed on this path)
- File: `extract.py:321`. `run.parse_json(..., repair=True)` makes a model call outside the `try` at `305-311`. Its exception goes up through `_extract_range` → `extract_file` → `extract_all`'s gather, which cancels everything and raises.
- How I know: ran (`sim2.py` case E). 10 files, one answers invalid JSON, the repair call raises `ConnectionError` → `TASK FAILS with ConnectionError`.
- Smallest fix: put the `parse_json` call inside the same `try/except Exception` (count it as `extract_failed`, return `[]`). With R2 fixed, the file becomes partial and is not cached.

### R4. An outage that starts after the first successful call is not stopped: every remaining file degrades and the wiki completes with placeholders
- File: `extract.py:483-492`. The abort needs `ok == 0`, so after one success it never fires. Rollup, brief, planner and pages then each fall back per unit.
- How I know: ran (`sim2.py` case D). 300 files, the model fails from call 4 on (with retries 2, about 890 failing calls, all fast): `completed, 297 degraded of 300`, no error. `report["failures"]` and `stats["extract_failed"]` do show it, so the run is visible but not stopped. Credit running out or a 429 storm part way through 1,500 files is the realistic case. Bad key and model-not-found fail from call 1 and do abort (Anthropic errors raise; `AnthropicChatStreamer` has no `try`).
- Smallest fix: abort on a run of consecutive failures, e.g. keep `consecutive_failed` per finished range and raise when it reaches 20 (reset on any success), instead of the `ok == 0` condition.

### R5. I5: in a non-English page, one H2 too many or too few makes every outline section "missing", so all of them are written again and inserted as duplicates
- File: `validate.py:250-263`, `_repair_round:381-393`.
- How I know: read. Translated headings match only "by position", and only when the H2 count equals the outline length exactly. Otherwise each outline title (English) is compared with Vietnamese headings by normalized title or containment, and none match. The writer prompt (`writer.py:26`) asks for headings in the page language, so in `vi` every page relies on the exact count. A small model that adds one H2 (for example a closing summary, or "Sources") or merges two leaves the page with N missing sections. `write_missing` then writes all N again and inserts each next to the translated one, which is the original I5 failure.
- Smallest fix: when the language is not English, match by position up to `min(len(titles), len(outline))`, and report as missing only the outline entries past the number of H2s present. Never report missing when `len(titles) >= len(outline)`.

### R6. I6: the full component key is always matched as a plain word, so single-segment keys (`api`, `services`, `components`) still reject ordinary sentences
- File: `brief_naming.py:288`: `names = [key] + ([last] if ...)`. The generic list and the 5-letter rule apply only to `last`, never to `key`.
- How I know: ran (`i6.py`). With components `api`, `services` and `components` added to the fixture, "Orders are exposed through the API [E1].", "The services create orders [E1]." and "Screens are built from shared components [E1]." are all rejected. `files.component_of` makes such keys for any file one directory deep (`api/main.py` → `api`, `src/components/X.tsx` → `components`). deepwiki-open itself has `api`. The new test uses only two-segment keys (`x/app`, `x/services`), so it does not catch this.
- Smallest fix: `names = ([key] if "/" in key else []) + ([last] if len(last) >= 5 and last.lower() not in SCOPE_GENERIC_NAMES else [])`.

## Minor

- m1. `extract.py:292-297` `_split_point`: the boundary nearest the middle has no distance limit. A range whose only boundary sits near one end splits into a 1-line half and a full half, and the full half is cut off again. Read. Fix: use a boundary only when it is within the middle half of the range, else use the middle line.
- m2. Chunk sizing vs output (`extract.py:372`): with a limit of `extract_out // 2` = 3,000 source tokens and the measured output/input ratio of about 2.4, every full-size chunk produces about 7,200 output tokens. It is first cut off at 6,000 (a wasted 6,000-token call), then split. This follows the brief's formula. Noting the cost for the 1,500-file run: `extract_out // 3` would avoid it.
- m3. I5 containment (`validate.py:261`): one heading can satisfy several outline entries ("Architecture Overview" matches both "Overview" and "Architecture"), so a section that was really dropped is not reported. The position rule also accepts any N headings, even wrong ones. Read. Fix: consume each heading once, matching in outline order.
- m4. I6 distinctive segments are still matched as plain words: a domain-named component such as `ui/app/orders` rejects "Users place orders [E1]" in any capability that does not reach it. Read. Fix: match segments only inside backticks or in path form, as the review suggested.
- m5. I10 (`understand.py:28-43`): handlers are compared by the last `.`/`#` segment only. A model handler written as `approve()` or left empty does not match the parser's, and the endpoint is kept twice. Read. Fix: strip `()` and, when the model's handler is empty, match on method and path within the same file.

## Items checked and found fixed

- C1 rest: `max_tokens=extract_max_out()` reaches the Anthropic streamer (`_stream.py:356` reads `model_config["max_tokens"]`). Split recursion terminates: at most 2 levels, both halves are non-empty for ranges over 40 lines, and original line numbers are kept (`number_lines(..., a)`). Salvage handles cuts inside a string, inside a nested object, after a comma, and in indented JSON (ran, `c1.py`: complete items kept at every cut point). Salvaged and degraded files are not cached.
- Cache: the key covers prompt version, model id, path, file sha, output cap and chunk limit. The file path is built from the hex key only. Writes are synchronous in one event loop, so two tasks in the same process cannot interleave on the `pid` temp name. `os.replace` works on Windows and Linux, and a locked or corrupt file reads as a miss. A hit deserializes into the same `FileExtraction` types. The `wikicache/understanding` subdirectory is ignored by the v1 cache listing (`io.py:101` filters names).
- I1: the current code sends `max_tokens` always and `temperature` only when the config has it. For `claude-*-5-5` the config has only `max_tokens`, so no temperature is sent, which avoids the 400. The changed assertion in `test_generator_llm_overrides` (max_tokens now present; temperature absent when the config has none) matches the intended behaviour and is not a weakening.
- I3, I4, I7, I8 and I9: the code does what the report says. I found no new defect.
- M5: the chunk limit is floored at 100, and the chunk test now runs with a positive limit.
- Widened `SCOPE_GENERIC_NAMES` (components, models, controllers, entities, domain, config, helpers, types, pages, views): justified. These are layer words that often appear in prose. The widening only reduces false rejections; the remaining defect is R6.

## Could not verify

- Whether the run's model thinks by default. The `claude-api` skill doc lists Claude Haiku 5.5 as "runs adaptive (on by default)", and `AnthropicChatStreamer` sends no `thinking` field. If so, thinking tokens count against the 6,000-token `max_tokens` and are not in the streamed text. That would cut off more extractions and makes R1 the main detection path. Check one real `extract` call's `usage.output_tokens` against `tok(answer)`.
- How Anthropic's token count compares with cl100k for code and JSON. Not measured, and it is irrelevant once R1 is fixed.
