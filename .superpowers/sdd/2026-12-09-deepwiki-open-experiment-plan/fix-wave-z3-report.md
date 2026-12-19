# Fix wave Z3

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = 1254 passed (baseline 1223 + 31 new in `tests/backend/understanding/test_und_fixwave_z3.py`). Tests written first (25 failed before the code). No existing assertion changed.

Gates: engine v1 diff (content.py, structure.py, prompts.py) empty; CR count 0 in page_checks, validate, files, model, engine_v2, rollup, understand and the test file; protected files untouched; no git writes, subagents, e2e, docker; `.env` and `docker compose config` not touched.

Files: page_checks.py, validate.py (wiring), files.py (`scope_hints`), model.py (`Understanding.scope_hints`, default empty), understand.py (sets it), engine_v2.py (`scope_digest`), rollup.py (`<scope>` in component and repo prompts), new test file.

## Items
1. `repoint_citations` (after `remove_bad`; the new label is added to `allowed`, so a repair round does not drop it). Fires only when the cite's prose is ONE sentence, names exactly one defined function/class, the cited file mentions none of the sentence's code-span names and its file name is not in the sentence, and exactly one file with exactly one range defines the name. A range already cited on the line makes the wrong cite go instead. First draft fired on 5 false sites in the replay (multi-sentence paragraphs, a cited file named in the sentence, a file that mentions another name of the sentence); each is now a must-not-fire test and the rule was tightened until the replay was clean.
2. `_SILENT_CLAIM` gained "quiet(ly)", "without throwing/showing/raising an error", "does not raise/throw/show". `_named_guards`: a silent sentence with no function of its own is judged against the guard functions the page names whose name shares a word with the sentence; decision is still `_guard_block_calls` (any call before the `return`), all candidates must be bare exits with a call. Bare-return block and Y14 #82 annotated `return None` shape are must-not-fire tests.
3. `check_table_counts`: "<Entity> is read/written/accessed in N places/ways" where a table on the page that mentions the entity has N data rows and the data.effect facts (distinct file+line, op by verb) of that entity are not exactly N. Unknown entity: kept. "called in N ways" is NOT handled (no facts to decide it; dropped for precision).
4. `check_export_claims`: "functions that <file> exposes/exports" (or "exposed by"). File = named in a code span, or the last file named earlier in the same paragraph ("this entry point"). Export list parsed for TS/JS (named, re-exports, declarations) and Python (`__all__`, defs, imports); `export *` or unknown file: kept. Removed when a code-span function declared in the snapshot is not exported, or, with none named, when the sentence speaks of changes/writes and no exported name is a write function. `index.ts` that exports the writes: kept (test).
5. `scope_hints(root, snap, filters)`: tree from `iterate_files` before the include filter, one line per partly indexed parent (cap 8 lines, 6 names), empty on a whole-repo run. Writer: `scope_digest` appends a `<scope>` block to the digest; rollup: component prompt and repo prompt carry it. No removal rule (D-41).

## Replay (harness in scratchpad/z3, real `validate._clean` on `pre_check_pages`; base = Z3 checks off)
- slice13: removal entries 96 -> 98. New fires, all right: architecture `Goal data is read in three places.` (table_count); web account `The guard's exit is a plain return, so the action stops without throwing or showing an error.` (guard; the clause-level partial removal of before is now whole-sentence); web tasks `Task data therefore lives in the server record ... changes reach the server through the client API functions that this entry point exposes.` (export_claim, audit J; the true first half goes with it) ; core-auth cite `google.py:11-25` removed (repoint target `routes.py:1018-1028` was already cited). New fires false: 0. Audit :90 was already removed in base; #63 and #82 stay kept.
- slice16: 81 -> 81, 0 new fires (right 0, false 0); no rewrite either.

## Concerns
1. Item 4's removal takes the whole sentence, so a true clause before ", and changes reach ..." is lost (coverage, not accuracy).
2. Item 1 deliberately never fires for Sources lines under multi-sentence paragraphs; the site shape (bullet with inline Sources) is covered, other wrong-file cites there are left alone.
3. Item 2's word-sharing match ("reload" in `createReloadActions.*`) is a heuristic; wording with no shared word is kept.
4. Scope lines also list `tests/` and `./` parents (cheap noise, 8 lines max).
5. No live run; prompt effect of item 5 unmeasured.
