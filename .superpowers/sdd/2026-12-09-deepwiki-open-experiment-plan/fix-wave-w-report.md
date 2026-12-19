# Fix wave W report

Package `deepwiki-open/api/services/wiki/understanding/`. Status: DONE_WITH_CONCERNS.

## Proof

- `tests/backend/understanding`: 499 passed (baseline 484, +15 new in `test_und_fixwave_w.py`).
- `tests/backend/services tests/backend/routers tests/backend/schemas`: 79 passed (baseline 79).
- `git diff --stat HEAD -- content.py structure.py prompts.py`: empty. New and edited files: UTF-8 without BOM, LF, 0 CR bytes.
- No commit, stash or checkout. `extract.py`, `run.py`, prompt and cache version untouched.

## Changes

- `reach.py`: `Shape(max_len, unique)` lattice; shapes proven from collection displays, names assigned once, `set`, `sorted(set(..))`, `dict.fromkeys`, return values of helpers; joined across callers (largest bound, unique only if all callers are). `len(x)` / `len(set(x))` comparisons decided from shapes. Handles `if key is not None:` with None/omitted argument. Proof text goes into `UseCase.unreachable`.
- `catches.py` (new): finds `try/except` around the call chain (route handler, wrapper such as `_call(op)`), class family (tuple/base class), classifies handler (re-raise, quiet swallow, `HTTPException(status, message)`, other error, unknown) and returns `Remap` / `Swallow` only when every path agrees; otherwise the guard stays.
- `fn_usecases.py`: remap sets Result to `status: message` (`str(exc)` keeps the guard's own message), merges rows that become equal, swallowed guards go to `unreachable`; validation facts of walked functions are checked for reachability; UI text lookup uses the remapped status/message.
- `ui_errors.py`: `type_statuses` filtered by function on the walk; `find_ui_text` takes extra statuses.
- `fn_pages.py`: Result cell prefixed with the status; test page header reworded (W4).
- `fn_mock.py`: required `*` from the field fact or a required / min_length >= 1 rule; no button made from a field's label.
- `fn_diagrams.py`: nullable FK (`X | None`, `| null`, `Optional[X]`, `nullable`) drawn `}o--o|`.
- Bug found late: the nullable regex had literal backspace bytes from an edit; fixed and checked no other file has them.

## Changed existing assertions (pinned wording that W4/W5 removed)

1. `test_und_engine_functional.py:54`: `"Coverage is estimated from test names."` -> `"lists the tests whose names match a scenario"` (W4).
2. `test_und_fixwave_t.py:236` (`test_t2_data_model_relations_and_status`): `e1 }o--|| e2` -> `e1 }o--o| e2`; the fixture key is `string | null` (W5 nullable relation).

## Offline slice (tasks, goals, auth, account, en-us; stub model)

| Count | Before | After |
|---|---|---|
| Exception rows, all use cases | 223 | 193 |
| Guards in `unreachable` | 8 | 34 |
| Test scenario rows (sum of test pages, approximate parse) | 301 | 271 |
| Tasks test page rows | 68 | 57 |

Use cases that changed (exceptions before -> after): ACC-01 15->13, AUT-01 12->10, AUT-02 22->20, AUT-03 6->4, AUT-04 11->9, AUT-05 11->10, AUT-06 8->6, AUT-07 11->9, AUT-10 11->9, GOA-02 4->3, GOA-03 12->11, TAS-02 7->5, TAS-03 8->5, TAS-04 15->12, TAS-05 15->12. Others unchanged.

The 34 `unreachable` entries by reason: 16 swallowed by a catcher that returns quietly, 8 uniqueness (`len(ids) != len(set(ids))` with de-duplicated input), 5 None/omitted-default argument, 4 size bound (`task_ids`), 1 literal flag (`check_csrf`). Of these, 8 existed before wave W.
Sniffed guards attached by module: W1 needed no code change (see cause 1); not separately counted.

## Audit items by cause

| Cause | Fixed | Not fixed | Not reproducible offline |
|---|---|---|---|
| 1 (module attachment) | none needed | - | the "attached by module" mechanism does not exist; guards join only if their function is on the walk (regression test added). The real mechanism is the caught/swallowed error, fixed under cause 3 |
| 2 (reachability) | 2, 3, 4, 6, 8, 9, 11, 12, 13, 14, 15, 16, 17, rows 51-58 | 5, 7, 10 (guard fires after a data-dependent `if not changed`; "may" is accurate); 18-20, 41-44, 50 (the `len > 100` half is not provable; only the uniqueness half is, and `ids` is mutated in one caller) | - |
| 3 (catcher) | 22, 24-28, 31, 32, 36, 38, 39, 49, 61 | 21, 23, 59, 60 (validator order); 30, 34 (unprotected `_lock_owner` call in the else branch, paths disagree) | - |
| 4 (coverage wording) | page header and no "not covered" text; the "-" is no longer a claim (62-72 as wording) | python schema tests with empty `targets` are still never linked, so some rows keep "-" | - |
| 6 (mock) | 40, 46 (button removed), required `*` restored, 45 (earlier wave) | 1, 48 (outside these changes) | - |
| 7 (ER) | 47 (nullable FK `}o--o|`) | - | - |

Items 29, 33, 35, 37 and 45-48 not listed above belong to other causes.

## Concerns

- Validator order (21, 23, 59, 60) needs an order the source does not state; left as listed.
- Remap needs all paths to agree; mixed paths keep the original row (by design, tested).
- Test-row sum is a line-pattern parse of the generated pages, so treat 301 -> 271 as approximate.
- `bc` missing in the shell; counts done with Python.
