# Fix wave X9 report

Status: DONE_WITH_CONCERNS

Suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` = **1180 passed** (baseline 1162; 18 new in `tests/backend/understanding/test_und_fixwave_x9.py`).

Gates:
- `git diff --stat HEAD -- api/services/wiki/content.py structure.py prompts.py`: empty.
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
- CR count 0 for `fn_phrase.py`, `origins.py`, `test_und_fixwave_x9.py`.
- No existing assertion changed. No file outside the functional package and the new test file was touched.
- No live e2e, no docker, no subagents, no git write commands.

## Files

- `api/services/wiki/understanding/fn_phrase.py`: new `_ERROR_CODE_ATTRS` and `_error_code_span(r)`; `_guard_statement` takes the span as the clause when the clause is empty and the rule has a message.
- `api/services/wiki/understanding/origins.py`: `_read_entity` skips a `select(Model.col)` whose column is not `id`.
- `tests/backend/understanding/test_und_fixwave_x9.py` (new, 18 tests). Written first; 9 failed before the code change, all on the intended shapes.

## Item 1 (Q-FA-15): error-code condition after the message

`_error_code_span` returns the condition as a code span (backticks turned into quotes, as the login row does) when all of these hold: `form == "reject"`, condition at most 160 characters, one `==` or `!=` comparison, one side an attribute named `sqlstate`, `pgcode`, `errno` or `code` (or `getattr(x, "<attr>", …)` with one of those names), the other side a str or int literal (not bool).

- Must fire: `getattr(cause, "sqlstate", None) == "55P03"` gives `Rejected with "Authentication state changed; retry the request" when `getattr(cause, "sqlstate", None) == "55P03"``. Also `exc.pgcode`, `exc.errno == 5`, `getattr(e, "code", None) == 409`, reversed operands.
- Must not fire: `goal is None`, `task.status == "active"`, `getattr(cause, "name", None)`, `in (...)`, non-literal right side, `and` conditions. These keep the message alone.
- Remapped login row: a statement that already has ` when ` is not given a second condition (`_raise_site_clause` unchanged; tested with the real build-then-remap sequence).
- A model clause is still used as is (tested).

## Item 2 (Q-FA-14): not-found wording only for a primary-key or entity read

`origins._read_entity` treats `select(Model.col)` as a lookup only when `col` is `id`. Other columns are skipped, so the walk falls through to the name-based fallback, which gives "" for `scalar`.

- Must keep not-found: `select(Goal.id)` (BR-GOA-41/42 shape, goals `public.py:413-421`), `select(Goal)` (BR-GOA-73 shape), `select(Task)` (BR-GOA-80 shape). Existing x7 test `six` (`select(Goal.id)`) still passes unchanged.
- Must not fire: BR-GOA-66 shape (`locator = await session.scalar(select(Task.goal_id)…)`; `locator is None and not await session.scalar(select(Task.id)…)`). `missing_entity` is "", `missing_parts` is ("", []), so `_not_found` is "" and the code span stays.

## Deviation from the brief

The brief says "a value from a column select (`select(Model.col)`) must not use not-found words". Taken literally, that would also drop BR-GOA-41/42, whose source is `select(Goal.id)` and which must keep not-found. I kept `id` as the one column that counts, because the brief itself describes it as a primary-key lookup. Concern: a column named `id` on a non-key table would still count; none was found in the audited shapes.

## Replay

Not run. I did not find a replay path for the slice21 pages in the package, so the rows are proven by unit tests on the audit shapes only. The rows expected to change are UC-OWN-03 E2 and BR-GEN-50 (item 1), and BR-GOA-66 (item 2, no longer "the task is not found"). Other rows could change where a guard compares `code`/`errno`/`pgcode`/`sqlstate` with a literal, or where a `select(Model.id)` local was previously named; these have not been checked against the live output.

## Concerns

1. `code` is in the error-code attribute set, so an HTTP-like `response.code == 404` guard also gets the span. This is what the brief lists, but it may be wider than intended.
2. `_read_entity` still walks nested calls after a skipped column select, so a nested `select(Model)` in the same expression could still name an entity. None found in the audit shapes.
3. Replay on slice21 was not run (see above); the page-level result is unverified.
