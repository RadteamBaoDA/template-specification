# Fix wave Z2

Status: DONE_WITH_CONCERNS

Suite: 1223 passed (baseline 1219; 4 new in `tests/backend/understanding/test_und_fixwave_z2.py`). No existing assertion changed. Tests were written first and failed before each fix.

Gates: engine v1 diff empty; `no_html(_replacement` count in fn_pages.py = 1; CR count 0 for understand.py, fn_phrase.py, the new test; protected files untouched; no git writes, subagents, e2e, docker; `.env` not read.

## Item 1: BR-GEN-70 cited the goal file

Root cause (found in the slice25 cache, not as the brief assumed): the two export checks are `rule.guard` facts (key `export_page.owner_kind_limit`), not `rule.validation`. Z1 limited `Fact.dup` to `rule.validation`, so the two guards shared one id and every lookup by id (`labels_of`, `idx`, `Understanding.fact`) returned the goal fact. All lookups were already by id; no renderer change is needed.

Fix: `unique_fact_keys` (understand.py) also sets `dup` for `rule.guard` facts of a shared key, only when the guards differ in condition or message (the grouping of `_guard_rules`). Equal guards stay one id (one rule), so the existing Z1 test `rule.guard` same key keeps one id. Removed the unused `Counter` import.

End-to-end test: two guard facts (same key, two files, different messages), `unique_fact_keys`, `merge_rules`, `PageBuilder.rules_page`. Both the statement row and the Traceability row of each rule cite only its own file. A validation-fact variant of the same test also passes; equal-message guards keep one id.

## Item 2: "given" on BR-GOA-46

Root cause: `rule_operands` parsed the fact's recorded `condition_text`, which for this guard is the extraction's words (`goal_id is None and not await session.scalar(...) returns no live task`), not Python. `ast.parse` failed, so operands were `{}` and `_says_supplied` returned False.

Fix (fn_phrase.py): `rule_operands` tries the rule's own `condition_text` (the source form chosen by X10/2) first and falls back to the fact's. This exposed a second defect in `_says_supplied`: the operands `Task.id` and `Task.deleted_at.is_` gave stems "id" and "is", so "no task ID is given" counted as a database operand. Stems of one or two letters are now ignored.

Test: exact sentence "Rejected when no goal is given and no task that is not deleted in the workspace matches the task identifier", real function source (`delete_task`, route calling it), fact with the recorded non-Python condition, rule with the source condition, through `rule_operands` then `_says_supplied` (the call at ~1332). Refused. "Rejected when no task ID is given and the goal is absent" (route operand) is not refused.

## Concerns

1. Guards of one key with equal condition and message in two files still share one id, so only the first file is cited (the same limit as before; they are one rule).
2. Facts of other kinds with a shared key and different content are unchanged (entities stay merged by design).
3. Stem rule: a database operand whose stem is two letters or fewer is never matched by wording. Real names of that size are rare.
4. No live replay. Expected changes: BR-GEN-70 cites `tasks/public.py:154-155` only; BR-GOA-46 wording is refused and re-asked.
5. Guard ids of colliding guards change (`rule.guard:export_page.owner_kind_limit#2`); caches keyed by the old id see a new id.
