# Final review A: Stage 1 (understanding) and Stage 2 (engine v2)

Reviewer: Opus, read-only. Scope: textutil, model, files, llm, fake, parsers, extract, graph, rollup, labels, brief, brief_naming, understand, frame, planner, context, generated, writer, validate, engine_v2, run, their tests, and the edits to `api/schemas/repo.py`, `api/schemas/wiki.py`, `api/services/wiki/tasks.py`.

Baseline: new suite 187 passed, regression 49 passed (re-run during review). Throwaway scripts live in `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/review-a/` (`ext_size.py`, `g3.py`, `misc.py`, `gen.py`).

"Ran" = confirmed by running code; "read" = inferred from reading the code.

## Critical

### C1. Extraction output does not fit the output budget: most real files will come back degraded
- Files: `extract.py:245-257`, `llm.py:66-68` (summarizer `max_out` 1500).
- The chunk limit follows GA A1 (input: `min(B(summarizer), file_max_tokens) - header`, about 5,300 tokens). But in the experiment the per-file call returns the whole outline (functions, calls with lines) and quoted facts, not a short summary. On the fixture's canned answers, output is about 2.4 times the input (`OrderService.java`: 313 tokens in, 747 out; `V1__orders.sql`: 65 in, 398 out). With `max_tokens` = 1500, any file over about 600 input tokens (about 100 lines) gets cut off. `parse_json_lenient` then fails. The repair call sees only the first 4,000 characters and has the same 1500-token limit, so the file ends up `degraded`, with no functions, no facts and no summary. On a real repo most service, controller and component files are over 100 lines. The graph, entries, labels, Brief and A6 symbol bodies would be built from a small fraction of the code, and G1, G2, H1 and H3 would all measure that loss and not the algorithm.
- How I know: ran (`ext_size.py`, output/input ratio on all 18 canned files); the truncation is inferred from that ratio.
- Fix: size extraction chunks by the expected output, e.g. an input limit of about `out(extract) / 3`, or give `extract` its own `max_out` (6,000 fits a 32K window) and lower the input limit to match. Also treat a cut-off answer (no closing brace, or output tokens near `max_tokens`) as "split this chunk", not as "repair". Report `extract_degraded` per run, so a person sees the loss.

## Important

### I1. `max_tokens` is not sent to most providers, so output budgets and the "unfinished" check are not enforced
- File: `llm.py:234-238`. `max_tokens` and `temperature` are set only when the provider's `model_kwargs` already has that key. Only 3 entries in `generator.json` have `max_tokens` (I counted key names only). For every other model, `out(role)`, `DEPTH_LIMITS` and the PC-19 check (`is_unfinished`, which compares against the requested `max_tokens`) have no effect. G3 output sizes are then not controlled. Read.
- Fix: always send the output limit, using the key that provider expects (`max_tokens`, `max_output_tokens` or `num_predict`).

### I2. One transport failure anywhere in Stage 1 or the planner fails the whole wiki
- Files: `extract.py:344` and `256`, `rollup.py:89` and `148`, `brief_naming.py:296`, `364`, `414`, `439` and `638`, `planner.py:167`, `203` and `224`. `Run.call` re-raises after 3 attempts, and the `asyncio.gather` calls have no `return_exceptions`, so one failed file, component, vote or planner call reaches `run_understanding_task` and marks the task FAILED. This can happen after hundreds of calls have already been made. Tasks the gather has already started keep calling the model in the background. Only page writing is protected (`engine_v2.py:118-127`). Read.
- Fix: catch the exception for each unit and give the same result as for invalid JSON: a degraded file summary, a degraded component, a missing vote, or the planner fallback (GA §6.3). Count these failures in `stats`.

### I3. Citations in the generated endpoint table are checked against the writer's allowed set, removed when block 2 overflows, and counted in the G2 figures
- Files: `engine_v2.py:87-93` (the parts are inserted before `validate_page`) and `context.py:137-153` (only fact rows that fit in block 2 add their labels to `allowed`).
- Ran (`gen.py`): with the writer budget at 2,000, one of the 3 endpoint-table citations is ungrounded and would be removed. On a real repo with more endpoints and config facts than block 2 can hold (20% of B), the table loses citations. The code-written citations are also counted in `citations_raw` and `citations_final`, which inflates G2, a measure of the writer's citations.
- Fix: add the labels of the rendered parts to `allowed` (AC-14: generated parts are trusted), and compute the G2 counts on the writer's text before `insert`, or skip the spans of generated parts.

### I4. A bare `host:port` or version number is treated as a citation, deleted from the text and counted as invalid
- File: `validate.py:134` (`_BARE`) and `235-240`. Ran (`misc.py`): "The API listens on 0.0.0.0:8001 and version 1.2:3" became "The API listens on  and version  is used.". Both tokens were counted as invalid citations. deepwiki-open's own docs and config talk about hosts and ports.
- Fix: treat a bare token as a citation only when its path is in the snapshot. Leave other tokens untouched and do not count them.

### I5. A required section is found only by an exact English title, so translated or reworded headings make every section look missing
- File: `validate.py:344-347` (the `language` parameter is unused). GA A9 asks for case-insensitive matching with aliases for translated titles. Outline titles are English. With `language=vi` (every engine test uses it), or a model that writes "Build, Run, and Configuration", every section counts as missing. `write_missing` then writes each one again and inserts a duplicate section next to the translated one, which doubles cost and content. The tests do not catch this, because the echo fake copies outline titles exactly. Read.
- Fix: tell the writer to keep the outline headings exactly as given, and match by normalized title, by position in the outline, or by a stored alias table for the wiki language. Never insert a section when a heading already sits at that place in the outline.

### I6. The FA-BRF-23 check removes ordinary sentences that contain common component names
- File: `brief_naming.py:275-279`. A sentence is rejected when it contains the last segment of any component key outside the capability's reach. On real repos those segments are words such as `app`, `api`, `services`, `components` and `models`. Ran (`misc.py`): "Users manage orders in the app [E1].", "The services create orders [E1]." and "Orders are exposed through the API [E1]." were all rejected. H1 counts these removals as "ungrounded sentences", and descriptions come out empty.
- Fix: match the full component key, or only segments that are distinctive (not common words, not in `GENERIC_NAMES`, longer than 4 letters), and only when they are used as a name (backticks or the path form).

### I7. A repo with no components crashes the frame
- File: `frame.py:144-151`. `_norm([])` calls `min()` on an empty list. Ran (`misc.py`): `ValueError: min() iterable argument is empty`. This happens for a repo with only docs, or one where every file is skipped or a test file.
- Fix: `rank_components` returns `[]` when there are no components. `build_frame` then gives the core pages only.

### I8. A capability without consensus can have an empty name, and resolved answers are never applied
- Files: `brief_naming.py:308-314` and `633-650`. When there is no medoid, the name stays as the skeleton left it, which is `""` for route, component and Other groups (`brief.py:359`). FA-BRF-12's fallback exists only for entity groups. When `resolve_unknowns` resolves `capability_naming` or `component_purpose`, it stores `k.answer` but never writes it back to `cap.name` or to the component purpose. The digest and every later prompt then show `- RTE : ...`. Read.
- Fix: fall back to the group's hint or route prefix (or the first vote's name, marked `inferred`), and apply resolved answers with confidence `inferred` (FA-BRF-32).

### I9. The glossary prompt omits the evidence the algorithm requires
- File: `brief_naming.py:431-438`. FA-BRF-15 sends each candidate "with the labels, comments and column comments found next to it". The code sends only `<term>DTO</term>`. With no context, the votes are guesses, and two votes that guess alike still count as consensus. The result reaches every writer prompt through block 7. Read.
- Fix: for each term, send up to 3 identifiers containing it (path:line) and the labels or comments on those nodes.

### I10. The same endpoint found by both the parser and the model is kept twice when the two keys differ
- File: `understand.py:36-48`. A model-emitted `contract.http.provides` is dropped only when its key is exactly the parser's key. A model that writes `{orderId}` instead of `{id}`, or leaves out the class-level `@RequestMapping` prefix, produces a second endpoint. That second endpoint becomes an extra entry for the same handler, changing entry counts, capability grouping (H1) and the endpoint table. Read.
- Fix: in files where the parser produced any `contract.http.provides`, drop the model's ones, or deduplicate by `(method, norm_http_path(path), handler fn)`.

## Minor

- M1. `api/schemas/wiki.py`: the 5 new `WikiCacheData` fields are written as `null` into v1 cache files (`asave` uses `model_dump_json()` with no `exclude_none`) and returned by `/api/wiki_cache`. The v1 behaviour is the same, but the cache files are not byte-identical to before. Ran nothing; read `api/schemas/io.py:13`. Accept, or exclude the fields when they are `None`.
- M2. `engine_v2.py:69-75`: `fixed_tokens` leaves out the digest (up to 1,500 tokens), related pages, `<generated>` and the tag text, so a page-mode prompt can be larger than `B(writer)` by that much. I did not see this on the fixture (`g3.py`: largest `write.page` 3,393 with B = 10K, sections ≤ B). Fix: count those parts in `fixed_tokens`.
- M3. Grounding is almost empty for page files. Every file summary's first source is the whole-file label `path:1-N` (`extract.py:329`), and block 3 adds the sources of every page file's summary to `allowed` (`context.py:164-175`). Any line range in any of the page's files is therefore "grounded". This follows GA (A1 sources plus A6 allowed), but G2's "inside the allowed set" says little. Report "grounded by an excerpt label" separately.
- M4. `brief_naming.py:540-554` (`ui_only_permission`): the API permission object must equal a reached function's `qualified` name exactly. The fixture's canned facts are written that way (`OrderController.approve`). A real model may write `approve`, `OrderController#approve` or the endpoint key, which would raise false unknowns. Also match `p.fn` in the reach, and the linked endpoint's fact key.
- M5. `extract.py:245`: the limit can be 0 or negative (the header alone is 625 tokens). Every line then becomes its own chunk. `test_und_extract.py::test_chunked_file_reduce` runs in exactly this mode (budget 400 is less than the 625-token header; ran: 300 one-line chunks), so it would pass even with broken chunking. Guard `limit` and use a budget above the header in the test.
- M6. `extract.py:292`: `key_symbols` with unknown names are kept. GA A1 drops them ("unknown names dropped"). Only `sources` filters them.
- M7. `planner.py:210`: when pass B returns only invalid files, the page ends up with `files=[]` and replaces the code selection. Keep the code selection when the filtered list is empty.
- M8. `planner.py:35`: `importance: Literal[...]`. One `"High"` makes the whole pass A invalid, and then the full fallback runs. Lower-case it before validation.
- M9. `labels.py:68-76` lists every simple path up to 4 hops (exponential in fan-out). `graph.find_entries` scans all facts for each entry. On a large repo this is a performance risk only.
- M10. `rollup.py:160-177`: the repo-summary prompt has no budget check (all components plus 2,000 README tokens) and no `reduce`. It can go over `B(summarizer)` on repos with many components.
- M11. Secrets: only `.env*` and `*.env` names are excluded. `.properties`, `.yaml`, `.json`, `.xml` and `.toml` files go to `extract`, and their 7-line windows go to `brief.question` (`brief_naming.py:560-571`). Redaction is out of scope; note this before running on a private repo.
- M12. `brief_naming.py:670`: the digest keeps `[E1]` references in capability first sentences. They mean nothing in planner and writer prompts; strip them.
- M13. `writer.py:210`: in section mode, one section call that fails after retries makes the whole page the placeholder (the gather raises). Catch the error per section.
- M14. `validate.py:301-308`: `fix_links` turns `![alt](img.png)` into `!alt`.
- M15. `validate.py:121`: `PATH` cannot contain spaces, so citations of files with spaces in the name are always removed.
- M16. `llm.py:185-193`: retries have no backoff, so rate-limit errors use up all 3 attempts at once.
- M17. `files.py:154`: `str.splitlines()` also splits on `\x0c`, `\x1c` to `\x1e`, `\x85` and U+2028/2029. Line numbers for such files differ from GitHub's, so citations and links point to the wrong lines. Normalize CRLF, then split on `\n`.
- M18. GA A9 lists `len(md) < min_chars` as a problem that triggers repair. The code only reports `short_page`.
- M19. `brief.py:308`: actor ids are built from the raw role name, which may contain spaces. They stay consistent with `_permission_actors`.

## Checked and found sound

- Security, `files.py`: `.env*` and `*.env` names are removed before any read or hash (line 124). Symlinks and paths that resolve outside the root are dropped (line 127); this is enough, including for symlinked directories. No path built from model output or repo content is ever opened: citations, templates and fact paths are only looked up in the snapshot dict. Every model claim that code relies on is checked first: fact quotes (±3 lines, ≥ 8 characters), a function's name on its first lines, call lines inside the function, planner keys, files and components against the inputs, vote actors against actor ids, unknown answers by a quote in a labelled excerpt, and citations against the snapshot.
- Concurrency: `Run.sem` is acquired only around the model call and is never nested, so nested gathers cannot deadlock.
- Paths with brackets (`src/app/[owner]/[repo]/page.tsx`): citation parsing, checking and removal work (ran, `misc.py`). The component key becomes `app/[owner]`, the slot key is sanitized, and the Mermaid label is quoted.
- Integration: the dispatch block is the only change to `tasks.py`. Defaults are `engine="v1"` and `wiki_type=None`, which takes the old path; the regression suite gives 49 passed. None of the owner's 6 files imports or mentions `understanding` (grep is empty; `git diff --stat` shows them modified, which I assume is the owner's own work).
- No production module special-cases fixture names (grep). Production modules do not depend on the echo responders: the prompt formats they parse are plain prompt text.
- Ledger items: the symlink fix is sufficient. Removing the broad `except` in `call_json` is correct. The duck-typed `component_edges(u.files)` works (`FileMeta.component`). The `ui_only_permission` rule follows FA-BRF-30 but is fragile (M4). The split_chunks ruling is sound for real budgets (M5 covers the degenerate case). The resources-only component rule matches GA 6.3 as amended.

## Coverage (Appendix A scope)

| Step | Implemented | Note |
|---|---|---|
| GA A1 file summaries (per-file extract, chunking, reduce, partial, degraded, sources) | partly | All steps present; output budget makes most real files degrade (C1); unknown key_symbols kept (M6) |
| GA A2 roll-up (reduce to level 4, merge_by_code, key_files/depends_on filter, sources ≤ 20, repo summary) | yes | Repo summary unbounded (M10); screen summaries out of scope |
| GA A3 frame (core + component + other slots, keys, sections, candidates, facts, generated) | yes | Crash on zero components (I7) |
| GA A4 ranking/budget (score, budget formula, k, other groups, files 40 / symbols 60) | yes | Glossary counted then dropped as App. A says |
| GA A5 pass A (batches ≤ 60 rows or by section, schema, rules) | yes | Case-sensitive importance (M8) |
| GA A5 pass B (need set, BM25 topic candidates, per_call, code selection, related) | yes | Empty selection overrides code (M7) |
| GA A5 post + fallback (AC-13 drop, reinsert, merge aliases, drop empty, titles, numbering, max_pages, index pages) | yes | |
| GA A6 context (caps, rollover, blocks 1-7, trimming, labels, allowed, source_hash, determinism) | yes | Allowed set too wide by spec (M3) |
| GA A7 writer (page/section mode, fits rule, assignment, purpose call, fence strip, repetition/unfinished retry) | partly | Unfinished check ineffective without max_tokens (I1); budget leaves out digest (M2) |
| GA A8 generated parts (component diagram, endpoint table, insert) | partly | Table citations not trusted (I3) |
| GA A9 validation (all citation forms, valid + grounded removal, links, Mermaid light, sections, F markers, one repair round, failed/text/issues, counts) | partly | Bare-token false positives (I4); no translated-title aliases (I5); min_chars does not trigger repair (M18) |
| FA §2 labels (sources/weights, classes, propagation 0.7/hop ≤ 4, combine, shared code, tiers, language preference) | yes | Field→column simplified per PC-10 |
| FA §3.2 skeleton (actors, entries, capability rules 1-7, entities, external systems, key flows, units, stack) | yes | Device actors not built (no signal) |
| FA §3.3 naming (capability votes with rotation/phrasing, medoid, description confirmation, actors; entities; purpose; glossary) | partly | Empty names on no consensus (I8); glossary without evidence (I9) |
| FA §3.4 verification (refs, tech claims, numbers, scope) | partly | Scope check over-removes (I6) |
| FA §3.5 unknowns and self-resolution (kinds, impact, max 20, quote check) | partly | Resolved answers not applied (I8); `ui_only_permission` fragile (M4); `rule_inconsistency`/`doc_conflict` not raised here |
| FA §3.6 confidence | yes | |
| FA §3.8 digest | yes | Refs left in (M12) |
