# Task 21 report: permission matrix and test scenarios

Status: DONE

## Files
- Created `api/services/wiki/understanding/fn_matrix.py`
- Created `tests/backend/understanding/test_und_fn_matrix.py` (3 tests)
- No other files edited. No fixture files touched. `fn_phrase.py` not created or edited.

## Deviations from the brief and why
1. Task 22 templates: `fn_phrase.py` does not exist yet, so titles, given and expected are plain English strings with the same slots. `build_scenarios(..., language=...)` accepts the argument and ignores it (PC-25 says English for any unknown language). Switch to the templates when Task 22 lands.
2. `scenario_words(s, uc, rules)`: an exception scenario has no link back to its exception record, so the raw words (`ident_words(condition)` + `text_words(outcome)`, or the main/boundary/role/state words) are captured at build time in `Scenario.words`. `scenario_words` normalises those words (lower-case, minus STOPWORDS, stemmed). `uc` and `rules` are accepted for the signature but not used.
3. `Scenario.field` and `rows` reuse: role scenarios carry the role name in `field`; state scenarios carry the state-machine field name in `field` and `[[state]]` in `rows`. Boundary scenarios carry the normalised input name in `field` and `[value, "accepted"|"rejected"]` rows.
4. `test_ui_only_permission` is built by hand (one UI action entry, one `auth.permission` fact with layer `ui`, a capability so the use case gets code ORD). The brief's `...` was completed this way; the "no endpoint grant" case is the absence of any api-layer permission fact.
5. No-auth case: `roles`, `allowed` and `ui_only` are empty and `statement` is set; `use_cases` still lists the ids.
6. `build_matrix` allowed cells come from the use case's permission precondition (role-major order, which matches the golden). Granting facts for `ui_only` are the `auth.permission` facts whose object is in the same object set as `fn_usecases._subjects` (replicated, not imported, because that function is private).
7. Query use cases get only the main scenario; command use cases get the full set. At most 30 scenarios per use case.

## Test output
- `tests/backend/understanding/test_und_fn_matrix.py`: 3 passed (fails on collection before the module existed).
- Full suite (`tests/backend/understanding`, excluding `test_und_fn_phrase.py`, see below): `163 passed, 28 warnings in 4.76s`.
- `test_und_fn_phrase.py` (another worker's Task 22 file) fails collection on its own because `fn_phrase.py` is missing. Not mine.
- CRLF check: `fn_matrix.py` 0, `test_und_fn_matrix.py` 0.
- Warning: pytest notes that the sync test `test_ui_only_permission` carries the module-level asyncio mark (same pattern as existing sync tests in other modules).
