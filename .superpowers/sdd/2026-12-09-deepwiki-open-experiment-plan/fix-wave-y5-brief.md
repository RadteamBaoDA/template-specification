# Fix wave Y5 — developer wiki v2: internal fact keys copied by the model

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-y4-report.md`. Evidence: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice6-design_run_report.json` — keys `removed_units` (59) and `pre_check_pages` (text before the checks).

Finding: 31 units were removed by the identifier check, and most of them are TRUE statements whose only fault is a code span holding an internal fact key that the extraction made up (`goal_ids_limit_guard`, `create_goal_insert`, `account_session.token_missing`, `goals.enabled`, `tasks.version`, `validation.title.required`, `_allow_attempt:throttle`, `shell.sign.out`). The model copies the key from the writer's fact block.

Scope: only `writer.py`, `engine_v2.py`, `page_checks.py`, `validate.py` under `deepwiki-open/api/services/wiki/understanding/`, tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y5.py`. Another worker edits `fn_*.py`, `reach.py`, `catches.py`, `graph.py`, `parsers.py`, `ui_errors.py`: do not touch. Not `content.py`, `structure.py`, `prompts.py`, `llm.py`, `api/chat/*`. No git commit/stash/checkout/reset. Never read `.env`. No subagents. See every new test fail first. General rules only.

## IN
1. Source side (writer fact block and any other block the writer prompt shows: rules, config, UI actions, labels): never show a synthesized key. For each fact show the real tokens only: the owning function / class name (`fn`), the real attribute, constant or config field name when it is a token that occurs in the cited lines, the text/label, the citation. A key counts as real only if it occurs as written in the cited file. Keep one stable handle the model does not need to print: the citation. Test: no synthesized key of a fixture model appears in any writer prompt; real names still do.
2. Check side (for keys that still slip through, and for label keys): before the identifier check, a code span that equals a fact key of the understanding model and does not occur in the repository is rewritten instead of removing the unit:
   - span inside parentheses with nothing else -> the parenthetical is dropped;
   - span is a whole table cell -> replaced by the fact's real name in a code span when it has one (config field, function), else by "—";
   - otherwise -> replaced by "a check in `<fn>`" for guard/rule facts, "`<fn>`" for other facts with a known function; no function known -> today's behaviour (unit removed).
   Sentence start is capitalised after the rewrite. Log rewrites in the run report (`rewritten_units`: page, from, to; cap 500).
3. Replay with the checks on `pre_check_pages` of slice6 (use the same Understanding the earlier replay used, or the best one you can load from the cache; say which): for each of the 31 identifier removals state KEPT-REWRITTEN / STILL-REMOVED-RIGHT (name is invented, not a fact key: e.g. grep the analysed repository `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS`) / STILL-REMOVED-WRONG.

## Done when
- From the clone root `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (other worker's transient failures: report, do not fix).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` empty; extraction prompt hash test still passes.

Write `fix-wave-y5-report.md` early and keep it updated. Return only: status, one-line test summary, concerns.
