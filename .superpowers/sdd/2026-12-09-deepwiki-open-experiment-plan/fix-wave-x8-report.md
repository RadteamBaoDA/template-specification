# Fix wave X8 report

Status: DONE_WITH_CONCERNS

Gates: `pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas` = **1079 passed** (baseline 1060; 19 new in `test_und_fixwave_x8.py`). `git diff --stat HEAD -- content.py structure.py prompts.py` empty. `grep -c "no_html(_replacement" fn_pages.py` = 1. Edited files LF (checked).

Changed assertion: `test_und_fixwave_x7.py::test_x7_2_one_rule_or_an_unknown_rule_keeps_the_fixed_sentence_path`, first assert. It said a one-rule row gives `""`; item 2 reverses that on purpose, so it now expects `If c, the system shows "title cannot be cleared".`. The unknown-rule and two-rule asserts are unchanged.

Files: `fn_phrase.py`, `fn_rules.py` (3 excluded Rule fields, `_code_text`), `origins.py` (`missing_parts`, split of `missing_entity`), `engine_functional.py` (one line: query rows call `exception_sentence`; it is the functional engine, not v2, but is not in the brief's list), new `test_und_fixwave_x8.py`.

## Per item

| Item | Root cause | Fix | Tests |
|---|---|---|---|
| 1 NW1 | `state_dependent_rules` tested quoted states against `condition_text + statement`; the statement is model text | `_code_text`: `condition_text` plus each fact's `condition_text` / `expression_text`; statement never read | `test_x8_1_*` (3): model statement quoting a state not listed; guard conditions still listed; calc read through fact expression |
| 2 one-rule rows | Query use cases (UC-GOA-09/10/11) are worded by `template_sentence` only, and `joined_condition` needed 2+ rules | `joined_condition` accepts one rule; new `exception_sentence` (guard row: `joined_condition`, else template) used by `phrase_use_case` and by the query branch of `engine_functional`. Source order per rule (`_row_condition`): clause; raise-site span instead when the condition is an `a or b` and the clause names no second part (`rule_info["compound"]`, BR-GOA-64 shape); else `when_code` (not-found words, else span). Old sentence only when all give nothing | `test_x8_2_*` (4) |
| 3 NL11 / NL9 | no-message guard went straight to `_rule_unworded` | In the no-message branch of `_phrase_batch`, a rejecting guard tries `_code_condition` (not-found words, then raise-site span) via `_guard_statement` (code appended); `_rule_unworded` only if none (form not reject, or span over 160 chars) | `test_x8_3_*` (3) |
| 4 NL13 | X7 refusal and not-found words covered only a whole bare-local condition | `origins.missing_parts` (top-level `or`/`and`, each part a bare local read -> entity); `Rule.missing_op/missing_parts`; `_not_found` words each part (not-found for reads, code span for others, glue or/and, vi hoặc/và); refusal of `is None` echo extended to those rules | `test_x8_4_*` (4) |
| 5 lead-in | repair answer keeps "The request is rejected when" | `_LEAD_IN` stripped at the start of `_guard_statement` (en and vi; also "Rejected when"); a clause that is only the lead-in becomes empty | `test_x8_5_*` (5 params) |

## Replay (stub pipeline, slice tasks/goals/auth/account/en-us; before = X7 `pages_3`, after = `x8/pages_2`)

| Item | Before | After | Earlier fix kept |
|---|---|---|---|
| 1 | Goal lifecycle lists BR-GOA-101 | not listed; BR-GOA-93/94/95/96, BR-ACC-07/19, BR-GEN-64/65 still listed | yes |
| 2 | "If the condition is not met" 199 lines | 22 (remaining: CSRF, http-exception handlers, BR-GOA-91 E2; no rule condition) | yes: multi-rule `joined_condition` unchanged; UC rows with a model/info statement unchanged |
| 2 rows | UC-GOA-11 E1 template | "If the goal is not found, ..."; C1 "If `len(self.milestones) + ... > 100`, ..."; UC-GOA-10 E1 raise-site span, E3 "If the task is not found, ..." | yes |
| 3 | "could not be worded" 31 | 3 (BR-GOO-15/17/18, not rejecting guards, outside the 6 cases) | yes |
| 3 cases | BR-GOA-80, 85 unworded | BR-GOA-80 "Rejected when the task is not found"; BR-GOA-85 "Rejected when `task.revision != expected_revision` (code stale_revision)" | yes |
| 4 | BR-AUT-25 "when the row is None, or ..." (real run) | stub: "when the auth session is not found or `row.expires_at <= now`" | yes: whole bare-local rules unchanged (X7 tests pass) |
| 5 | 0 in stub (needs a model) | 0; unit-tested | n/a |

## Concerns

1. UC-GOA-09/11 C2 (BR-GOA-64) shows `len(task_ids) > 100`, not the full `... or len(set(task_ids)) != len(task_ids)`. `Rule.condition_text` already lost the duplicate clause under the X5/5 dedupe proof (`dead_clauses`); the span is the rule's own condition and is consistent with the rule page, but it is not the audit's "complete" span. The "prefer the raise site" rule is in place and unit-tested; the data feeding it is shortened.
2. BR-GOA-91 (UC-GOA-10 E2) stays on "If the condition is not met": its form is `unknown` (condition text "ZoneInfo(...) raises ...") and `_code_condition` only words rejecting guards, so the direction is never guessed. 7 of the 8 rows get a condition.
3. Items 4 and 5 have no page-level evidence (stub has no model); the compound words show only on fallback (model sentence refused and repair refused).
4. The 3 `is None` span lines in the stub rise (13 to 38) because the code span is used for non-read locals; reads say "not found".
