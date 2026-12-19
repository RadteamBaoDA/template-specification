# Fix wave J report

Status: DONE_WITH_CONCERNS (one failure outside this wave, see below)

Test summary: `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` -> 1 failed, 322 passed.
Failing: `test_und_engine_functional.py::test_run_task_functional` (KeyError 'engine' in `c.run_report`, raised at
`run.py` area). Not touched by this wave; `run.py` is being edited by the other worker. Baseline before my edits was 314 passed.
`test_und_fixwave_j.py` alone: 8 passed. `order_app.golden.json` unchanged (golden tests pass).

## Per item

- J1 `api/services/wiki/understanding/fn_usecases.py:38-44`: `CALL_VERBS` constant, verbatim from the brief.
  `_call_trigger` (`:226-235`) builds the verb set from the method class (unknown method -> empty), the first word of
  the client function name, and every word of literal path segments after a `{}` segment (from `norm_http_path`).
  Words go through `_trigger_words`, so they get the same stemming and stop-word filter as the candidate words.
- J2 `fn_usecases.py:244`: `if not have & verbs: continue` replaces `if not shared: continue`. Ranking
  (`-shared, dist, key`) is unchanged, so `shared == 0` candidates can now win. No qualified candidate keeps the
  existing "no match" result.
- J3 `fn_usecases.py:597-612` (`_title`): for a client-call entry that is not a query, the label and the handler's
  top business label are skipped; the title is the name-words branch (name words + entity business name). Queries and
  non-call entries are unchanged. Empty-title fallback to `uc_id` kept.
- J4 `api/services/wiki/understanding/fn_pages.py:502`: actor bullets are `- {cell(actor)}` with no `cites(...)`.
  The "No actor found in code." line still cites.

## Changed existing assertions (listed as the brief requires)

1. `tests/backend/understanding/test_und_fixwave_d.py:202`: `d.title == "Delete task"` -> `d.title == "delete task"`.
   Behaviour changed by J3 (the DELETE client-call title is now built from the function name, lower-cased).
2. `tests/backend/understanding/test_und_fixwave_f.py:84`: `"- MANAGER " in section` -> `"- MANAGER\n" in section`.
   Behaviour changed by J4 (no citation after the actor name).

## New tests

`tests/backend/understanding/test_und_fixwave_j.py` (8 tests): the four trigger cases from the brief (POST unrelated ->
not found, POST with "Save" -> found, PATCH "Mark {title} {state}", POST `/goals/{}/accept-plan`), DELETE with "Delete
task" + "Load current task", `_title` for POST createTask with trigger "Save" and entity "Task" -> "create task",
a title-never-empty check, and the feature page actor-bullet check. It imports `F`, `fn` from `test_und_fixwave_d`
and `_builder` from `test_und_fixwave_f` (module-level helpers, reused not copied).

## Not verified / concerns

- `test_run_task_functional` failure is in the other worker's area (`run.py` / report shape); not investigated further.
- J1 path-segment words use `ident_words`, so a hyphenated segment such as `accept-plan` is split into words; this is
  what the accept-plan test relies on and it passes.
- Line endings: all edited and new files checked, 0 CR bytes.
