# Fix wave M — stop over-attribution; word rules from the code's own messages

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit any file of the package except
`extract.py` and `run.py`. Tests: `tests/backend/understanding/test_und_fixwave_m.py` (new); change an existing
assertion only where this brief changes the behaviour it pins, and list each one in the report. Python 3.11 in the
image: no nested same-type quotes inside f-strings. No new model call kinds.

## Evidence

Second audit of the generated pages against the source:
`d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round2.md`
(read its "new errors" and "remaining gaps" sections; the pages audited are in
`…/umwelt-os/slice5-functional_pages/`, the model in `…/umwelt-os/slice5-functional_wiki.json`).
Wrong statements 13.7 %, vague 24.6 %. The errors fall into the classes below; each item names the audit's example.
For every item: first reproduce the example offline (see Acceptance), find the actual cause in the code, then fix
the cause. Where my guess of the cause is wrong, fix the real one and say so in the report.

## M1 — a rule never merges facts of different classes

Example: login shows "password must be 12–128 characters"; `LoginRequest.password` is 1–128
(`core/auth/schemas.py:62`), 12–128 belongs to another class in the same file (`:35`). Likely cause: validation
facts merged by field name. Rule: the merge key of a validation rule includes the owner class
(`Class.field`); two classes never merge unless both map to the same data entity column through an explicit
link that already exists in the code. A rule shown in a use case shows only the facts that are on that use case's
walk (a merged rule with one fact on the walk must not bring the others' values).

## M2 — length of a list is not a length of text

Example: "Milestone titles are limited to 100 characters"; 100 is the number of milestones
(`modules/goals/schemas.py:40`), the title limit is 500 (`:21`). Rule in the deterministic validation wording: when
the fact's `quote` (the source line) shows a collection type (`list[`, `List[`, `set[`, `tuple[`, `[]`, `Array<`,
`conlist`) the wording is `<Field> may contain at most <n> items` / `at least` / `between … and … items`. The field
name in the statement is the field itself, never a field of its elements. A worded statement produced this way is
final: the phrasing model must not rewrite it (see M5).

## M3 — an error-mapping branch belongs to a use case only when that error can occur on its walk

Example: "Create task" lists "task cannot be found" and "conflicts with the current state" because every task
handler goes through one wrapper that maps `TaskMissing` / `TaskConflict` to HTTP errors
(`modules/tasks/routes.py:39-60`). Rule: a guard fact whose condition tests an exception type (`exc is X`,
`isinstance(exc, X)`, or the fact was extracted from an `except X` clause — look at the real facts' `attrs` to see
how they are recorded) is kept in a use case only when another fact on the same walk raises `X`
(`attrs.exception_type == X`, compare the last dotted segment). Kept ones are worded from the raising fact, not as
a separate step. On pages, such a fact never appears as its own rule ("http exception").

## M4 — writes far from the handler are "may"

Example: "Create task … updating the related goal's progress": the goal write is in a helper of another module and
runs only when the task is linked to a milestone (`modules/goals/public.py:519-528`). Rule: a `data.effect` whose
function is in another component than the use case's provider handler, or that is located after a guard/branch in
its own function (any `rule.guard` of that function with a smaller line number), is conditional: the step reads
`may` (`The system may update <Entity>.`), the summary line is `Side effects (conditional): …`, and the use case's
goal sentence and title never mention it. Pass this flag to the phrasing prompt and keep "may" in the template
fallback.

## M5 — rules are worded from the code's message, and polarity is fixed by code

Examples: BR-AUT-15 and BR-GEN-39 inverted; "shows 'stale_revision'" instead of the real message. Rule for a guard
rule's statement, in order:
1. the guard has a `message`: statement = `Rejected with "<message>"` plus, when a readable condition exists,
   ` when <condition>`; the message is copied verbatim.
2. no message: `Rejected when <condition>`.
`<condition>` is produced by the phrasing model from `condition_text` + `negated` exactly as today, but the prompt
states the polarity in words ("the request is rejected WHEN the following is TRUE: …") and the answer is one
clause, not a sentence about what "must" hold. The surrounding frame (`Rejected with … when …`) is added by code.
Error codes (`stale_revision`) are shown only as `code <x>` after the message, never as the message.
Deterministic validation statements (previous wave, M2) are not sent to the phrasing model at all.

## M6 — a rule does not name an operation it is not part of

Examples: BR-AUT-26/48 "Sign-in is rejected…" for invitation and Google-link code; task/export rules shown as goal
rules (BR-GOA-23/30/36). Rules:
- capability of a rule: (a) the capability of the use cases whose walk contains one of its facts, when unique;
  (b) the type-use criterion; (c) the file criterion only when the rule's file is in the same component as that
  capability's provider handlers; else `GEN`. Remove the looser file criterion added in the previous wave.
- wording: the phrasing prompt for a rule receives `applies to: <titles of the use cases whose walk contains it>`
  (empty when none) and the instruction not to name any operation, screen or actor that is not in that list or in
  the rule's own facts. With an empty list the statement is impersonal ("Rejected when …").
- the "Inconsistency" flag between two rules is raised only for two facts of the same `Class.field` (M1 key).

## M7 — one client call used from two screens is two use cases

Example: `updateTask` is called from the task list's done checkbox and from the edit form
(`apps/web/src/modules/tasks/task-list.tsx:348`, `task-form.tsx:212`); there is one use case, traced to the
checkbox. Rule: for a client-call entry, group its callers by (screen, trigger action) from the backward walk; each
distinct group with a found trigger becomes its own use case (same back-end walk, own title from its trigger label
and screen, own step 1). At most 4 per client call; the rest fold into the first.

## M8 — permissions from framework dependencies (plain code, no model)

Gap: no permission is stated anywhere, though the routers declare them
(`modules/tasks/routes.py:30-36`: `dependencies=[Depends(require_workspace_write), …]`). Add a parser pass for
Python files: `Depends(<name>)` / `Security(<name>)` in a router constructor (`APIRouter(… dependencies=[…])`),
in a route decorator's `dependencies=[…]`, or as a handler parameter default / `Annotated[…, Depends(<name>)]`,
where `<name>`'s words contain one of `require, permission, role, admin, owner, auth, scope, access, verify` →
fact `auth.permission` with `attrs = {"subject": "", "action": <name words without "require">, "object":
<METHOD path of the handler, or the router prefix for router-level>, "layer": "api", "via": <name>}`, located at
that line, `fn` = the handler (router-level: every handler of that router gets the fact through its own copy, key
includes the handler). Use-case pages list them under Preconditions as `Requires <action words>` and the
permission matrix code may use them where it already consumes `auth.permission` (read `fn_matrix.py`; do not
invent roles: with an empty subject the matrix is unchanged). `# ponytail: FastAPI only; add other frameworks'
guards (Spring @PreAuthorize is already extracted by the model) when needed`.

## Acceptance on the real repository (offline, no model)

Rebuild the Understanding and the functional model for the slice
(`tasks,goals,auth,account,en-us`) from the extraction cache with a stub model — the previous workers left scripts
in `C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` (`offline_*.py`, and their reports
`fix-wave-k-report.md`, `fix-wave-l-report.md` next to this brief say how they ran the acceptance). Read the cache
or a copy only; never write to `~/.adalflow/wikicache/understanding`; no docker, no real model. Show before/after:

- M1: rules attached to the login use case that mention password length: values and source lines.
- M2: the statement of `GoalCreate.milestones` max 100.
- M3: "Create task": no step or exception from `routes.py:39-60` unless raised on its walk; say which remain and
  why. "Delete task" keeps "task not found".
- M4: "Create task": goal write marked conditional; title/goal without it.
- M5: statements of the guards behind BR-AUT-15 and the stale-revision rule (template form with a stub).
- M6: number of rules per capability; where the three task/export rules of the audit now sit.
- M7: use cases for `PATCH /api/v1/tasks/{}` (expect two: checkbox and form) with their triggers.
- M8: `auth.permission` facts found for `modules/tasks/routes.py` and `modules/goals/routes.py`; the
  Preconditions of "Create task".

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass (354 before you
  start, plus yours). Golden: list every difference with its reason before updating exactly those.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-m-report.md`:
status, test summary lines, per item M1–M8 the real cause found and what changed (file:line), the acceptance
figures, changed assertions / golden differences, anything not verified or not done. Final message to the
controller: status, test summary lines, acceptance table, concerns — under 35 lines.
