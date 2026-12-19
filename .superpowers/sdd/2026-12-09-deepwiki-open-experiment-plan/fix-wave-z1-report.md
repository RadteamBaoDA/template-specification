# Fix wave Z1

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = **1219 passed** (baseline 1213; 6 new in `tests/backend/understanding/test_und_fixwave_z1.py`, all passing). No existing assertion changed. Tests were written first; before the fix 6 of the new tests failed (the 3 async ones and 3 sync ones, with the defect visible in the assertion text, e.g. `'Task#1' != 'Task'`).

Gates:
- `git diff --stat HEAD -- api/services/wiki/content.py structure.py prompts.py`: empty (engine v1 unchanged).
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
- CR count 0 for `model.py`, `understand.py`, `rollup.py`, `test_und_fixwave_z1.py`.
- The six protected files were not touched.
- No git write commands, no subagents, no live e2e, no docker, `.env` not read, `api/config/*.json` not read.

## Files

- `api/services/wiki/understanding/model.py`: `Fact` gets `dup: int = 0`; `Fact.id` is `kind:key` plus `#dup` when `dup` is set. The key is never changed.
- `api/services/wiki/understanding/understand.py`: `unique_fact_keys` now suffixes only `rule.validation` facts that share `(kind, key)`, and sets `dup` instead of changing `key`.
- `api/services/wiki/understanding/rollup.py`: `_shown_names(u)` gives key -> real directory (`component_dir`) and back. Used in: the component prompt (`<component dir="...">` replaces `key="..."`, edge lines), the component `depends_on` answer (mapped back to keys), the repo-summary component lines, and the repo-summary `main_flows` components (mapped back to keys). Keys, ids and slugs are unchanged.
- `tests/backend/understanding/test_und_fixwave_z1.py` (new, 6 tests).

## Item by item

1. **Suffix too broad (X10b regression).** Root cause: `unique_fact_keys` changed `Fact.key` for every colliding kind, so the entity `Task` became `Task#1`/`Task#2` and the suffix reached page text. Fix: suffixing is limited to `rule.validation`, and the disambiguator lives in `Fact.dup` (in the id, not the key), so `key`, `_fact_code` and Traceability never show `#n`. Tests: entity `Task` in .ts and .py keeps one key and one id; a `rule.guard` with a shared key keeps its id; two validation facts with one key and different messages get distinct ids and render as `export_page.owner_kind_limit (custom)`. X10b tests pass unchanged.
2. **Rollup and repo summary used the id.** Fix as in Files. Tests: the component prompt and the repo-summary prompt for `apps/web/src/modules/goals` contain `apps/web/src/modules/goals` and not `apps/web/modules/goals`; the output key stays `apps/web/modules/goals`; a `depends_on` answer given as the real directory maps back to the key.

## Deviations from the brief

- Item 1 is done by an id-only field (`Fact.dup`) instead of a suffix on `key`. This keeps the suffix out of every key-based lookup and out of page text, with no per-renderer stripping. `model.py` is in the understanding package, so it is within the allowed files.
- Item 2 also changes the component prompt's `key=` attribute and the edge lines, not only the rollup and repo-summary text: the brief's test requires the id to be absent from the whole prompt text.

## Concerns

1. Colliding validation facts now have ids such as `rule.validation:owner_kind_limit#2`. Any persisted cache or evidence keyed by the old `#`-less id of a second validation fact will not match. No live run was done to check this.
2. Item 1 end-to-end (rendered Traceability on a live slice24 run) is not exercised; the test covers `_fact_code` and the id, not the full page builder. Replay not run.
3. Two components that share one real directory would show the same name in the rollup prompt; the back-map keeps the last one. Not seen in the audit shapes (`ponytail:` comment in code).
4. The rollup prompt now shows directories for components; the model's answers that use the id are still accepted (both forms map back).
5. The six protected files remain modified/untracked as they were before this wave.
