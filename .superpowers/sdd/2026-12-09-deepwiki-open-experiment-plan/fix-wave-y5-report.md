# Fix wave Y5 report

Status: DONE_WITH_CONCERNS

Tests:
- `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` -> 729 passed, 0 failed.
- `tests/backend/understanding/test_und_fixwave_y5.py` -> 11 passed. 10 failed before the code change (the 11th, "known name is not rewritten", passes before and after as a pin).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` -> empty.
- Extraction prompt hash test (`test_extraction_prompt_is_unchanged`) passes; `extract.py` and `context.py` untouched.
- CR check (`count(b'\r')`) = 0 for writer.py, engine_v2.py, page_checks.py, validate.py, the new test file.

## Files changed
- `api/services/wiki/understanding/writer.py`: `_CTX_ROW`, `fact_shower(u, snap)` (line ~229), `build_page_prompt`, `_section_prompt`, `write_page`, `write_section` take an optional `show` (default `None` keeps the Y4 `fact_columns` view, so the Y4 test still applies). New imports: `Snapshot`, `Understanding`, `fn_name`, `real_name`.
- `api/services/wiki/understanding/page_checks.py`: new helpers `_occurs`, `fn_name` (l.534), `real_name` (l.540), `_rewrite_span` (l.562), `_invented` (l.590), `_rewrite_keys` (l.599); `check_identifiers` gets `rewrites` argument and calls `_rewrite_keys` after `_unprefix` (l.647).
- `api/services/wiki/understanding/validate.py`: `Validation.rewritten_units`; `_clean` passes `acc["rewrites"]` to `check_identifiers`; `validate_page` fills `rewritten_units` with the page key.
- `api/services/wiki/understanding/engine_v2.py`: `REWRITTEN_UNITS_CAP = 500`; `_Out.rewrites`; `_write_content_page` builds `show = fact_shower(u, snap)` and passes it to `write_page` and `write_section`; `rewritten_units_report` (l.127); report key `rewritten_units`.
- New: `tests/backend/understanding/test_und_fixwave_y5.py` (11 tests).
- No existing assertion changed.

## Item 1: source side (fact block) - DONE
- Real cause: the writer shows `| kind:key | attrs | [cite]() |` (context.py `_row`). The key is the extraction's own label; most keys are not in the code (`goal_ids_limit_guard`, `create_goal_insert`, `account_session.token_missing`). The model copies them.
- Change: `fact_shower` shows `| kind | name | attrs | [cite]() |`. `name` = `real_name`: the key when it occurs as written in the cited file; else an attribute (`name`, `handler`, `target`, `field`, `action`) when it occurs in the cited lines; else the last segment of the key when it occurs in the cited lines; else the owning function (`fn_name`, qualified name); else an em dash. Attribute before last segment: the last segment alone gave `out` for `shell.sign.out` (a coincidental word in the cited lines). An owner that differs from the name goes into attrs as `fn=`. The citation stays the handle.
- Rows on real slice6 facts (printed): `config.value:goals.enabled` -> `enabled`; `rule.guard:goal_ids_limit_guard` -> `lock_owned_goal_links`; `ui.action:shell.sign.out` -> `onSignOut` (handler attr, `fn=UserMenu`); `ui.action:retry` -> `retry` (`fn=AccountDeletionDialog`); `config.value:orphan.setting` -> `—`.
- Tests (seen failing first): `test_fact_rows_show_the_real_name_or_the_owning_function`, `test_no_synthesized_key_reaches_the_writer_prompt_and_real_names_do` (both ImportError before), `test_text_that_is_not_a_fact_row_is_left_as_it_is` (ImportError before).

## Item 2: check side (span rewrite) - DONE
- Real cause: the identifier check removed the whole sentence for an invented key, though the sentence was true.
- Change: `_rewrite_keys` runs before the identifier loop. A code span equal to a fact key (`u.facts`) that is invented (`_invented`) is rewritten (`_rewrite_span`):
  - whole table cell -> `real_name` in a code span, else `—`;
  - parenthetical holding only the span -> the parenthetical is dropped;
  - otherwise `a check in `fn`` for `rule.*` facts, `` `fn` `` for others; no owning function -> left for the removal (today's behaviour);
  - sentence start capitalised.
  Rewrites go to `rewrites` as `{from, to}`; `Validation.rewritten_units` -> report `rewritten_units` (cap 500).
- Tests (seen failing first, TypeError/ImportError before): `test_key_in_a_sentence_becomes_a_check_in_its_function`, `test_rewritten_sentence_start_is_capitalised`, `test_key_in_parentheses_alone_is_dropped`, `test_key_that_is_a_table_cell_gets_the_config_field_name`, `test_table_cell_key_without_a_real_name_gets_a_dash`, `test_key_without_a_function_keeps_todays_removal` (failed only on the new keyword argument), `test_rewritten_units_report_is_capped_at_500`.

## Judgment calls (not literal in the brief)
- "Does not occur in the repository": for dotted or underscore names this is a literal occurrence test (`_occurs` on the snapshot text), not `known_at`. `known_at` accepts `_allow_attempt:throttle` and `proposal.tasks.due` because every word part occurs somewhere. Routes and paths (spans with `/`) keep the identifier check's own rule, because a route's literal form is not in the code (`DELETE /api/...` parenthetical was wrongly dropped in an earlier try). Owner can overrule.
- Key occurrence is checked against the whole cited file (as the brief says); attribute and last-segment tokens against the cited lines (as the brief says).
- `fact_shower` is threaded through `write_page`/`write_section` as an argument (not through `context.py`, which is out of scope). `engine_v2.py` is the only caller.

## Item 3: replay on slice6 pre-check pages - DONE (with one remaining case)
- Understanding: loaded offline from the extraction cache (`~/.adalflow/wikicache/understanding`) with `understand()`, stub model, filters `tasks,goals,auth,account,en-us` (slice6 request). 6575 facts, 376 functions, 129 files. Saved as `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/y5/u.json`. Script: `scratchpad/y5/replay.py`.
- Fidelity: with the rewrite disabled the same replay removes 29 identifier units, against 31 in the original run. Close, not exact (the in-memory Understanding of the run may differ slightly from the cache). Treat the figures as approximate.
- Classification of the 31 identifier removals (repo grep for the spans: `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`):
  - KEPT-REWRITTEN: 30. Examples: `goals.enabled` table cell -> `enabled`; `rule.guard` sentences -> "A check in `lock_owned_goal_links`"; `- the session token is missing (`account_session.token_missing`);` -> parenthetical dropped; `create_goal ... (create_goal_insert)` -> parenthetical dropped; `shell.sign.out` -> `UserMenu`.
  - STILL-REMOVED-RIGHT: 0.
  - STILL-REMOVED-WRONG: 1 (architecture, "Feature availability is set through `goals.enabled`, and multi-workspace behavior is controlled by `multi_workspace_enabled`."). Cause: `goals.enabled` is a `config.value` fact with no owning function; the brief's rule ("no function known -> today's behaviour") removes the sentence, although the config field `enabled` is real. See concern 1.
  - KEPT-OTHER: 0 (after the literal-occurrence change).

## Concerns
1. Brief rule vs. real name: a config or attribute fact with no owning function is still removed (#7 above). Owner decision: use the real name in a code span when there is no function.
2. Quality of some `` `fn` `` rewrites: "Accepting a plan runs `AcceptPlanButton.onClick`" becomes "runs `ProposalReview`" (the owning component, not the handler); a partial table cell gets "| `milestones` / a check in `GoalForm.addMilestone` |". Both follow the brief's wording; a better rule needs the owner's call.
3. Not run: offline acceptance slice with the stub model and a fresh page write; no real model run. The replay covers the check side only (the writer side was tested with a fixture and by printing the rows of real facts).
4. `show=None` still falls back to the Y4 `fact_columns` view (kept for the Y4 test). The engine always passes `show`, so production never reaches the fallback.
5. Needed from the other side: none.
