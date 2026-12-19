# Task 20 report: use cases (FA section 4.1)

Status: DONE

## Files

- Created `api/services/wiki/understanding/fn_usecases.py`
- Created `tests/backend/understanding/test_und_fn_usecases.py`
- Not touched: `model.py`, `graph.py`, `labels.py`, `brief.py`, `fn_rules.py`, `understand.py`, `tests/fixtures/**`, `fixture_llm.py`, the six protected files, Task 18 files.

## Tests

- `test_und_fn_usecases.py`: `4 passed`
- Full new suite `tests/backend/understanding`: `160 passed, 27 warnings` (warnings are pre-existing pytestmark-on-sync-test notices, same pattern as other modules).
- CRLF count is 0 for both new files.

## Golden

No mismatch. `test_fixture_use_cases_golden` passes against all three golden use cases (UC-ORD-01, UC-ORD-02, UC-ORD-03), including steps, exceptions, preconditions and postconditions.

## Deviations and choices (not fixed by the brief)

1. `build_use_cases(u, brief, rules, *, language="en")`: added a keyword-only `language`, needed because `text_for_key` takes a language. Positional signature unchanged.
2. `walk(u, handler_id, rules)` is public and returns `(function id, Fact | Edge)` pairs. Internally a shared-`seen` DFS (`_visit`) lets a query group with several handlers visit each function once.
3. Actors precedence: permission subjects, then the kind actor (`External client`, `Timer`, consumer broker or `Message producer`), then `Any authenticated user` (if `auth.filter` exists), then `User (not determined)`. The brief's backend-only test needs the kind actor before the auth fallback.
4. Entries outside every capability get code `GEN`. The brief does not say.
5. Output order: command use cases first, then queries, each by first entry id. Ids follow PC-21 (commands by handler qualified name, then queries by screen key). The backend-only test expects endpoint before job, which this ordering gives.
6. Adjacent same-type steps merge: differing slot values become sorted unique lists, and `entity` is always a list after a merge. Merging is applied after the >12 rule, which turns all check steps into one `check {count, rules}`.
7. State precondition from a status guard with no transition in reach: `values: []`, entity and field taken from the guard subject (`Order.status`).
8. Merged validation exception: `rule` holds the comma-joined rule ids.
9. A `result` step is added per handler that has a navigation or success/info message.
10. `UC-ORD-01` has `confidence: "inferred"`, because its `Order` constructor call edge is inferred and the brief says a walked inferred edge makes the use case inferred. The golden does not check confidence.
11. Test bodies: `test_check_steps_merge_over_12` and `test_backend_only_use_cases` build small `Understanding` objects by hand. `test_ids_stable_after_rename` renames the action by text substitution on the JSON dump, then rebuilds the brief with `build_skeleton`.

## Final pytest tail

```
tests/backend/understanding/test_und_fn_usecases.py::test_fixture_use_cases_golden PASSED
tests/backend/understanding/test_und_fn_usecases.py::test_backend_only_use_cases PASSED
tests/backend/understanding/test_und_fn_usecases.py::test_check_steps_merge_over_12 PASSED
tests/backend/understanding/test_und_fn_usecases.py::test_ids_stable_after_rename PASSED
4 passed, 3 warnings
...
tests/backend/understanding: 160 passed, 27 warnings
```
