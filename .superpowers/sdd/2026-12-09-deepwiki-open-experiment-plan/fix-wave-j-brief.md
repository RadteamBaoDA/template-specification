# Fix wave J — trigger of a client-call use case must agree with the call's verb

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Files you may edit: `api/services/wiki/understanding/fn_usecases.py`,
`api/services/wiki/understanding/fn_pages.py` (item J4 only), and tests in `tests/backend/understanding/` (new file
`test_und_fixwave_j.py`; change an existing assertion only where this brief changes the behaviour it pins, and list
each one in the report). Another worker edits `io.py`, `routers/wiki.py`, `tasks.py`, `run.py`, `page.tsx` right
now: do not touch them. Python 3.11 in the image: no nested same-type quotes inside f-strings.

## Why (measured on the real repository)

A use case built from a client call site (`ui_action:call:METHOD path`) takes its trigger from the `ui.action` fact
that shares most words with the client function's name and the path (`_call_trigger`). Measured result:

| client call | trigger chosen | verdict |
|---|---|---|
| `createTask` POST /api/v1/tasks | "Load current task" | wrong: a load action, shares only "task" |
| `updateGoal` PATCH /api/v1/goals/{} | "Retry" | wrong |
| `fetchGoals` GET /api/v1/goals | "New goal" | wrong |
| `deleteTask` DELETE /api/v1/tasks/{} | "Delete task" | right |
| `updateTask` PATCH /api/v1/tasks/{} | "Mark {title} {state}" | right |
| `acceptPlan` POST …/accept-plan | "Accept plan" | right |

The wrong trigger then becomes the use case's title ("Load current task" for creating a task).

## J1 — verb classes

Module constant in `fn_usecases.py`:

```python
CALL_VERBS = {
    "POST": ("create", "add", "new", "submit", "save", "send", "start", "invite", "upload", "import", "confirm"),
    "PUT": ("update", "edit", "save", "change", "rename", "mark", "toggle", "set", "move", "complete", "apply"),
    "PATCH": ("update", "edit", "save", "change", "rename", "mark", "toggle", "set", "move", "complete", "apply"),
    "DELETE": ("delete", "remove", "clear", "revoke", "discard", "cancel"),
    "GET": ("view", "open", "load", "show", "refresh", "search", "filter", "export", "download", "list", "review"),
}
```

The verb set of a client-call entry = the stems (same `stem` as `_trigger_words`) of: the class of its HTTP method
(the method is in the entry's fact, see how `_call_trigger` reads the path; unknown method -> empty class), the
first word of the client function's name (`createTask` -> `create`), and every word of a literal path segment that
comes after a `{}` segment (`/goals/{}/accept-plan` -> `accept`, `plan`).

## J2 — candidate rule in `_call_trigger`

A `ui.action` candidate (same location filter as today) qualifies only when its word set (`have`, as computed
today) intersects the verb set. Among qualified candidates the ranking is today's (`shared` words, distance, key);
`shared == 0` no longer disqualifies a qualified candidate. No qualified candidate -> today's "no match" result
(function name as words, `found = False`).

## J3 — title of a client-call use case

`_title`: for a client-call entry (`is_call_entry(first)`) that is not a query, the title is built from the client
function's name words (the existing last branch: name words plus the entity's business name when not already in
them), not from the trigger label. The trigger label stays where steps and notes use it today. Queries and
non-call entries are unchanged. `_title` still never returns an empty string.

## J4 — no citation on actor bullets (`fn_pages.py`, `PageBuilder.feature`)

The "Who Uses It" bullets print the actor name only (no `cites(...)`): the same two citations were repeated on
every bullet. The "No actor found in code." line keeps its citation.

## Tests (`tests/backend/understanding/test_und_fixwave_j.py`)

Build the smallest Understanding that `_call_trigger` needs (see how `test_und_fixwave_d.py` builds client-call
entries; reuse its helpers by import if they are module-level, else copy the minimum):
- POST `createTask` with actions "Load current task" and "Retry" on the walk -> not found, label = "create task".
- the same plus an action with label "Save" -> found, label "Save".
- PATCH `updateTask` with "Mark {title} {state}" -> found.
- POST `/goals/{}/accept-plan` `acceptPlan` with "Accept plan" -> found.
- DELETE `deleteTask` with "Delete task" and "Load current task" -> "Delete task".
- `_title` for the POST `createTask` entry with a found trigger "Save" and entity business name "Task" ->
  "create task" (contains both words, not "Save").
- feature page: "Who Uses It" bullets carry no citation link.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (314 before you
  start, plus yours). `order_app.golden.json` must not change; if a golden test fails, stop and report the exact
  difference instead of editing the golden.

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-j-report.md`:
status, test summary line, per item what changed (file:line), changed assertions, anything not verified.
Final message to the controller: status, test summary line, concerns — under 12 lines.
