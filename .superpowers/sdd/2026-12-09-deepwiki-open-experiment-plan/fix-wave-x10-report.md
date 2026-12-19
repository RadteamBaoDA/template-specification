# Fix wave X10 report

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = **1209 passed** (baseline 1195; 14 new in `tests/backend/understanding/test_und_fixwave_x10.py`, all passing). No existing assertion was changed.

Gates:
- `git diff --stat HEAD -- api/services/wiki/content.py structure.py prompts.py`: empty.
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
- CR count 0 for `fn_pages.py`, `fn_phrase.py`, `fn_rules.py`, `test_und_fixwave_x10.py`.
- `git status` of the six user files (`api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`): unchanged by this wave. Not touched.
- `git diff --stat HEAD` on the functional package prints nothing because `api/services/wiki/understanding/` is untracked, so the change was checked by reading the edits, not by that command.
- No live e2e, no docker, no subagents, no git write commands, `.env` not read, `api/config/*.json` not read.

## Files

- `api/services/wiki/understanding/fn_phrase.py`: `_says_supplied` (item 1). Keeps the rule-level refusal when no operand is a request value. When some operand is a request value, it now refuses only if the sentence names a non-payload operand by its worded last name (`goal_id` -> "goal id", case-insensitive, word boundary).
- `api/services/wiki/understanding/fn_pages.py`: `cell()` (item 3). Splits the text on CommonMark-style code spans (`` `+ … `+ `` with equal-length runs). Outside spans it escapes `<`, `>`, `|` as before. Inside spans it escapes only `|` that is not already escaped. Added `_CODE_SPAN` regex.
- `api/services/wiki/understanding/fn_rules.py`:
  - item 2: new `_stated_condition(recorded, forms)`. `_guard_rules` uses it instead of `forms[0][1]`. The source form (the longest one) replaces the recorded condition unless the recorded condition has strictly more `Compare` nodes than the source form.
  - item 4: `_validation_rules` group key gains the normalised message for `constraint == "custom"` only. Other constraints keep the old key. The bare-field join compares `k[1:3]` as before.
  - added `import ast`.
- `tests/backend/understanding/test_und_fixwave_x10.py` (new, 14 tests, written before the code; 10 failed before the change, 4 passed as they describe unchanged behaviour).

## Item by item

1. **FA-RUL-17 per operand.** Tests: `BR-GOA-46` text with `goal_id` (db) and `task_id` (payload) is refused; the same with a dotted `task.goal_id` is refused; a sentence that says "given" about `task ID` only is accepted; a rule with no request operand is still refused (x6 test unchanged and passing).
2. **Partial condition does not replace a fuller one.** Found the replacement point: `_guard_rules` set `condition_text = forms[0][1]` (the sorted-first source form) over `recorded`. Tests: an 8-comparison recorded condition with a 4-comparison source form keeps all 8; a covering form is used unchanged; a fuller source form still replaces a shorter recorded one; an integration test through `_guard_rules` keeps all 8.
3. **Code spans not escaped inside.** Security test first: `<script>alert(1)</script>` outside a span is `&lt;script&gt;…`; inside a span it is literal in backticks and no raw `<` or `>` remains outside spans. The `&lt;=` case: `` `auth_session.expires_at <= datetime.now(UTC)` `` now renders raw inside the span. The pipe inside a span is escaped once, not doubled. The M-18 test (`cell("a|b <img …>\nnext")`) is unchanged and passing.
4. **BR-GEN-70 merge.** Found the merge: `_validation_rules` grouped validation facts by (owner, target, constraint) only, so two `export_page.owner_kind_limit` custom checks with different messages (goal and task) became one rule and the first fact's citation was shown. Tests: different messages give two rules, each with its own fact; identical messages in two files still merge into one rule with both facts.

## Deviations from the brief

- Item 2 coverage rule is narrower than "parts cover every comparison". A plain subset test broke three existing x3/x5 tests, whose recorded condition is the placeholder `"x"` with no comparisons. So the recorded condition is kept only when it states strictly more comparisons than the source form. The brief's must-fire and must-not-fire shapes still hold.
- Item 4 applies the message key only to `custom` constraints. The brief says two guards that compare to different literals are different rules. Validation facts carry no literal, only `constraint` and `message`, so I limited the split to `custom` to avoid changing layered `required`/`min`/`max` merges. If the real export guards are extracted with another constraint, this fix does not reach them.

## Replay

Not run. I did not find a replay path for the slice22 functional pages in the package (same as X9). The rows are proven by unit tests on the audit shapes only. Rows expected to change: BR-GOA-46 (item 1, no longer silently accepted), BR-GEN-65 (item 2), the BR-GEN-41 family (8 code spans, item 3), BR-GEN-70 (item 4). Other rows that contain a `custom` validation with two messages, or a guard whose source form is shorter than its recorded condition, could also change. These are not checked against live output.

## Concerns

1. Item 2 cause not confirmed by a run. Reading `guards.guard_form` on the BR-GEN-65 source (`core/auth/recovery.py:35-45`) gives all 8 comparisons, so the 4-part cut is most likely from another fact's source form in the same group (the longest-form choice now handles it) or from the recorded condition. I did not reproduce the exact cut; the unit test uses the audit's text.
2. Item 4 depends on the export guards being extracted as `rule.validation` with constraint `custom`. Not verified against the extraction of slice22.
3. Item 1 names an operand by its words. A sentence that says "given" about a route value and also names a db operand's words would still be refused (false positive possible; none found in the audit shapes).
4. Item 3 pairs backtick runs the CommonMark way within one line; a span that crosses a line break is not matched and its `<` is escaped (safe, but it would show `&lt;` if such a span exists).
5. The item 4 message key applies only to `custom` constraints (see Deviations).
