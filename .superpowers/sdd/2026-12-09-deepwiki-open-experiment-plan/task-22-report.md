# Task 22 report: phrasing, step lock, slot check, templates, rule statements

Status: DONE

## Files
- Created `api/services/wiki/understanding/fn_phrase.py`
- Created `tests/backend/understanding/test_und_fn_phrase.py` (11 tests: brief's 8 test names, completed; plus template completeness, slot text mapping, guard fallback, vi template, echo lock)
- Edited `api/services/wiki/understanding/fake.py`: added only `ECHO["uc.phrase"]` and `ECHO["rule.phrase"]` (re-read before editing; other entries untouched)

## Deviations from the brief
1. Extra template keys (en and vi): `actor_screen`, `result_no_message`, `result_no_screen`. Used only when a step has no label, no message or no screen, where the brief's single template would print an empty quote.
2. `slot_check` matches state and role names as case-sensitive, word-bounded phrases (not stemmed or case-folded), reading "equal" literally.
3. Title and goal from the model are used only when the step lock passed and they pass the slot check; otherwise code fallbacks (action label + entity business name; template of the result step).
4. Rule statements: validations with a standard constraint get templates; non-standard validation constraints get `rule_fallback`; guards and calculations are model-phrased in batches of 20; transitions keep their code statement (no template exists for them; left as-is).
5. Rule slot check: states and roles are those named in the rule's own source text; numbers are taken from that source text.
6. `templates_used` counts every sentence replaced by its template, including all of them after a failed lock.

## Test output
- `tests/backend/understanding/test_und_fn_phrase.py`: 11 passed
- `tests/backend/understanding` (full new suite): 174 passed, 29 warnings
- Regression set (`test_wiki_task`, `test_wiki_tasks_api`, `test_wiki`, `test_wiki_content`, `test_wiki_structure`): 49 passed
- Golden E2 sentence `If Số lượng is invalid, the system shows "Quantity must be at most 100; Quantity must be at least 1".` is produced by the template path (test passes).
- CRLF count 0 and no BOM on all created and edited files.
- No fixture names checked in code; `order_app` golden and fixture files not touched.
