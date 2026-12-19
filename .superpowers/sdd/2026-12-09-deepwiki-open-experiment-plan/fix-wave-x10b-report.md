# Fix wave X10b report

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = **1213 passed** (baseline 1209; 4 new in `tests/backend/understanding/test_und_fixwave_x10b.py`, all passing). No existing assertion was changed. Tests were written first; the new file failed at collection before `unique_fact_keys` existed.

Gates:
- `git diff --stat HEAD -- api/services/wiki/content.py structure.py prompts.py`: empty (engine v1 unchanged).
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
- CR count 0 for `fn_phrase.py`, `fn_pages.py`, `fn_rules.py`, `understand.py`, `test_und_fixwave_x10b.py`.
- The six protected files (`api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`): not edited by this wave. Their `git status` lines are the same as at the start of the session.
- No git write commands, no subagents, no live e2e, no docker, `.env` not read, `api/config/*.json` not read.

## Files

- `api/services/wiki/understanding/understand.py`: new `unique_fact_keys(facts)` (item 1), called in `understand()` right after the last sniffer (before `bind_templates`, `find_entries`). Added `from collections import Counter`.
- `api/services/wiki/understanding/fn_phrase.py`: `_says_supplied` (item 2). Operands are matched by stem as well as worded form. Only the clause holding the "given/supplied/provided/in the request" word is searched (clause separators: `, ; and or when if unless while because but`).
- `tests/backend/understanding/test_und_fixwave_x10b.py` (new, 4 tests).

## Item by item

1. **Citation of same-key facts.** Root cause: `Fact.id` is `kind:key`. Two `rule.validation` facts from two files with key `owner_kind_limit` shared one id, so `Understanding.fact()` / `labels_of()` (both `idx`, first wins) returned the first file for both rules. Fix at the source: `unique_fact_keys` gives every fact whose `(kind, key)` is shared a `#n` suffix on its key. Rule grouping is unchanged (it keys on target/constraint/message). Tests: same key in two files with different messages gives two rules, each rule's fact resolves to its own path and label; non-colliding keys are unchanged.
2. **"given" per operand, by stem.** `goal_id` now matches "goal" (stem) and so "goal ID" / "goal id" / "goal". Must fire: `Rejected when no goal is given and the task is absent`, `no goal id is given`, `no goal is supplied`. Must not fire: `Rejected when no task ID is given and the goal is absent`, `the goal is absent, and no task ID is given`, `no task is given` (payload operand only). Existing X10 tests still pass unchanged.

## Deviations from the brief

- Item 1 is fixed in `understand()` (a key change for colliding facts only), not in `_validation_rules`. The brief's wording ("citation lookup is by key") pointed there, but no change in the rule code can separate two facts whose ids are equal. The brief's test is written against the rule output and `Understanding.fact()`, not the rendered Traceability row, which I did not run.

## Concerns

1. `unique_fact_keys` changes `Fact.key` for colliding facts across the whole run (e.g. `owner_kind_limit` -> `owner_kind_limit#1`, `#2`). Any stored evidence or cache keyed by the old key text would see the new text. No live run was done to check that.
2. Item 1 is tested at unit level only (`_validation_rules` + `Understanding.fact`). The end-to-end path through `understand()` and the rendered Traceability row is not exercised by a test.
3. Item 2 clause split: a "given" clause that names a payload operand and also the words of a database operand (e.g. `no task ID for the goal is given`) is still refused. Same false-positive risk as in X10 concern 3; none in the audit shapes.
4. Item 2 stem match is a plain word match on the stem, so `goal` in an unrelated noun in the same clause would also count. Not seen in the audit shapes.
5. The six protected files remain modified/untracked as they were before this wave.

## Replay

Not run (no replay path for the slice23 functional pages in the package, as in X9/X10). Rows expected to change: BR-GOA-46 (item 2), BR-GEN-70 (item 1, now cites `modules/tasks/public.py:154-155` only; the brief gives that as the task export's lines).
