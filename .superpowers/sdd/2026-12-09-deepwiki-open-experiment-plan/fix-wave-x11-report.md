# Fix wave X11
Status: DONE_WITH_CONCERNS. Suite 1261 passed (baseline 1254; 7 new in tests/backend/understanding/test_und_fixwave_x11.py). No existing assertion changed.
Gates: engine v1 diff empty; no_html(_replacement count 1; CR 0 in guards.py, fn_phrase.py, new test; protected files untouched; no git writes.

1. Qualifier (fn_phrase.py `_drops_qualifier`, called in `_phrase_batch.refusal`): for each attribute operand of the rule's condition, words minus generic tail (id, at, on, value, data); if >=2 words remain, the last word is absent from the sentence and an earlier word is present -> refused (then repair call). If still refused, the fallback statement adds the raise-site condition as a code span. Test: BR-AUT-13 sentence refused, "session token hash" kept, generic segments do not fire.
2. try/except form (guards.py `_except_form`): `try: x = call(..)` + `except (A, B) as e:` + `raise Other(..)` gives form reject, condition "call(..) raises A or B". Bare `raise` / `raise e` -> not a guard. phrase_rules states it code-built (no model call): `when \`ZoneInfo(filter.timezone) raises ZoneInfoNotFoundError or ValueError\``. Tested through merge_rules + phrase_rules.
3. Step text (phrase_use_case, template branch only): a condition check step with a rule statement and no catcher `shown` message says "...does not break this rule: BR-xxx: Rejected with "<msg>" when <cond>". Model sentences that pass are untouched. Tested through phrase_rules + phrase_use_case.

Concerns:
- `expires_at`: the generic tail `at` leaves one word, so no qualifier check (cannot be done without false fires on `x.expires_at`); only `<stem>_<qualifier>` names with a non-generic qualifier fire.
- Qualifier match is by 5-letter prefix, so a near-synonym counts as named.
- Item 2 requires the try body to be one statement containing a call; other try bodies stay form unknown.
- Item 3 changes every template-worded condition check step (not only UC-AUT-08); sentence now ends in the rule statement. No live replay.
