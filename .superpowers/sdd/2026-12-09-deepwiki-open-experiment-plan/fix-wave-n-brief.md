# Fix wave N — lifecycles: one machine per entity field, states from code, free assignment

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit any file of the package except
`extract.py` and `run.py`. Tests: `tests/backend/understanding/test_und_fixwave_n.py` (new); change an existing
assertion only where this brief changes the behaviour it pins, and list each one in the report. Python 3.11 in the
image: no nested same-type quotes inside f-strings. No new model call kinds. The extraction prompt and
`EXTRACT_PROMPT_VERSION` stay as they are (the cache of 1,434 files must stay valid).

## Evidence

Lifecycle pages of the last run: `d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice6-functional_pages/fn-lifecycle--*.md`.
Target source: `~/.adalflow/repo/RadteamBaoDA_Umwelt-OS` (read only).

- Task has three pages: `fn-lifecycle--Task.md` (six states, no text), `fn-lifecycle--Task-status.md`
  (only `[*] --> inbox`), `fn-lifecycle--Task-deleted_at.md` (a "state" named `datetime.now(UTC)`).
- Goal: only `[*] --> active`; its four states are missing.
- All have empty `## States`, empty diagrams, empty Traceability tables.

What the code says: `modules/tasks/schemas.py:9` `TaskStatus = Literal["inbox", "todo", "in_progress", "blocked",
"done", "cancelled"]`, default `inbox` (`:20`); `modules/goals/schemas.py:12` `GoalStatus = Literal[...]`, default
`active`; `modules/tasks/public.py:508` `task.status = next_status` (any state to any state, from the request);
`modules/goals/public.py:1016` `if goal.status != "active":` (a guard that depends on the state). The cache has
`data.enum TaskStatus` only from `apps/web/src/modules/tasks/types.ts`; Python `Literal` aliases gave no enum fact.

For every item: reproduce offline first (see Acceptance), find the real cause, fix the cause; where my guess is
wrong, fix the real one and say so in the report.

## N1 — one machine per (entity, field)

`build_state_machines` (fn_rules.py) makes one machine per entity *fact*; the same entity declared in several files
(TS type, ORM model, schema) gives several. Rule: group entity facts by entity key; one machine per
(entity key, normalised field name). States = union over the group; initial = first non-empty default in a fixed
order (ORM column default, then entity-fact defaults sorted by path). Page id `fn-lifecycle--<Entity>` when the
entity has one machine, `fn-lifecycle--<Entity>-<field>` otherwise.

## N2 — states come from an enumeration, found by code

a. Enum sniffer in `parsers.py` (plain code, inferred facts, skipped when a `data.enum` with the same key already
   exists from extraction): Python `Name = Literal["a", "b", ...]` (also multi-line), Python
   `class Name(str, Enum)` / `(StrEnum)` / `(Enum)` members with string values, TS `type Name = 'a' | 'b'`
   (also multi-line), TS `enum Name { A = 'a' }`. Fact kind `data.enum`, key = the name, `attrs.values` in source
   order, lines = the declaration.
b. Enum lookup for a field, in order: the field's declared type is an enum key (strip `Optional[...]`, `| None`,
   `Mapped[...]`); else an enum whose normalised key equals normalised `<Entity><field>` (`TaskStatus` for
   `Task.status`); else none. Same-named enums from several files: union of values, order of the first.
c. States keep the enum's source order (not sorted).

## N3 — what is not a lifecycle

A field is a state field only when its name matches `STATUS_RE`, or it has an enum by N2b and at least one
transition. A transition whose target is not a plain value (anything other than letters, digits, `_`, `-`, space;
for example `datetime.now(UTC)`, `None`, a call) is dropped from machines; if that leaves a field that fails the
test above, no machine (the `deleted_at` page disappears; the delete effect stays where it already is, in the use
case and rules). A machine with no states, no transitions and no initial value is not produced.

## N4 — free assignment, found by code

Sniffer in `parsers.py` next to the write sniffers (same key style `<kind>:<path>:<line>`, same
enclosing-function fallback): for every state-like field name (STATUS_RE on the attribute name):

- `<var>.<field> = <rhs>` (Python and TS; not `==`), and keyword `<field>=<rhs>` directly inside `Entity(...)` or
  `.values(...)` / `update(Entity)...values(...)`, and TS object `{ <field>: <rhs> }` passed to
  `prisma.<entity>.update/create` — keep the table small; list in the report which idioms are covered.
- Entity: constructor name, or the variable name equal to an entity key ignoring case and `_`
  (`task` -> `Task`, `goal_row` no). Unresolved: no fact.
- RHS a string literal or `Enum.MEMBER`: fact `state.transition`-compatible with the existing rule builder
  (`from` empty = any, `to` = the literal), inferred, unless extraction already has a transition to that value in
  the same function.
- RHS anything else (a variable, an attribute of the request): fact kind `state.assign`,
  attrs `{entity, field, function}`; meaning "this function sets the field to a value it receives".
  Inside a constructor call this is the initial value from input, not a change: attrs `on_create: true`.

`StateMachine` gets `free_in: list[str]` = ids of the use cases whose walk contains a function with a
`state.assign` fact (not `on_create`) for this entity field, and `evidence` (fact ids) for citation.
A walk reaches helper functions through the call graph already; if `_apply_task_patch` is not on the walk of the
"edit task" use cases, find out why and report it (do not special-case).

## N5 — the page

`lifecycle_page` (fn_pages.py), in this order; a part with nothing to say is not printed (no empty heading, no
empty diagram, no empty table):

1. `## Purpose and Scope` — as today.
2. `## States` — one bullet per state in order: `- <state>`; the initial one `- <state> (initial)`. No `###` per
   state. Cite the enum fact (and the default's fact when there is one).
3. `## Changes of State` —
   - one sentence per transition as today (from, to, use case titles), through the same `_part` call as now;
   - when `free_in` is not empty, one fixed sentence by code, no model:
     `The <field> of <Entity> can be set to any of the states above in: <use case titles>. The analysed code
     sets no order between the states.` cited with the assign fact. If guards restrict it (N6 found some), the
     second sentence becomes `Restrictions are listed under Rules That Depend on the State.`
4. `## Rules That Depend on the State` — N6.
5. `## Diagram` — only when there is at least one transition. For a free machine without transitions: no diagram.
6. `## Traceability` — only when it has rows.

## N6 — rules that depend on the state

Rules (guards, calculations, effects already built) that belong to this machine: the rule's entity is the
machine's entity or its facts lie in a function that reads the entity (use what the rule already carries; no new
analysis), and its condition text mentions the field (`status` as a whole word after normalising
`goal.status`/`Goal.status`) or compares with one of the machine's states in quotes. List each as
`- <rule id>: <statement>` with the rule's citations (limit 2). Example expected: the goal guard at
`modules/goals/public.py:1016`. Cap 12, sorted by rule id; a rule appears once.

## Not in this wave

`setattr(obj, name, value)` loops (goal update), order of states inferred from guards, completion-time effects.
List in the report what you saw of these so the spec can name them as limits.

## Acceptance on the real repository (offline, no model)

Rebuild the Understanding and the functional model for the slice (`tasks,goals,auth,account,en-us`) from the
extraction cache with a stub model — the previous workers left scripts in
`C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` (`offline_*.py`; `fix-wave-k-report.md`,
`fix-wave-l-report.md`, `fix-wave-m-report.md` next to this brief say how they ran it). Read the cache or a copy
only; never write to `~/.adalflow/wikicache/understanding`; no docker, no real model. Show before/after:

- list of machines (entity, field, states in order, initial, transitions, free_in titles);
- Task: exactly one machine, six states in the source order, initial `inbox`, free in the edit/mark use cases;
  no machine for `deleted_at`;
- Goal: one machine, four states, initial `active`; the rule from `public.py:1016` under N6 (or the reason it is
  not there);
- AccountDeletionOperation and Owner machines: before/after (they must not get worse; say what changed);
- the rendered text of the Task and Goal lifecycle pages (stub model), in the report;
- count of `data.enum` and `state.assign` facts added by the sniffers on the slice, with five examples each, and
  any false positive you saw.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (370 before you
  start, plus yours). Golden: list every difference with its reason before updating exactly those.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-n-report.md`:
status, test summary lines, per item N1–N6 the real cause found and what changed (file:line), the acceptance
figures and page texts, changed assertions / golden differences, anything not verified or not done. Final message
to the controller: status, test summary lines, acceptance table, concerns — under 35 lines.
