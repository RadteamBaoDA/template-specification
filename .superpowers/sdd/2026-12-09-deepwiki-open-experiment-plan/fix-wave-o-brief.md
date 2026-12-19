# Fix wave O — short function ranges, rule placement, shared provider walk, actors, branch conditions, label crossing

Repository: `d:/Project/AIProject/template-specification/deepwiki-open`. Read
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/implementer-rules.md`
first (binding). Package: `api/services/wiki/understanding/`. You may edit any file of the package except
`extract.py` and `run.py`. Tests: `tests/backend/understanding/test_und_fixwave_o.py` (new); change an existing
assertion only where this brief changes the behaviour it pins, and list each one in the report. Python 3.11 in the
image: no nested same-type quotes inside f-strings. No new model call kinds. Extraction prompt and
`EXTRACT_PROMPT_VERSION` unchanged.

## Evidence

Third audit of the generated pages against the source:
`d:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-slice-round3.md`
(pages in `…/umwelt-os/slice6-functional_pages/`, model in `…/umwelt-os/slice6-functional_wiki.json`; source at
`~/.adalflow/repo/RadteamBaoDA_Umwelt-OS`, read only). Wrong statements 14.0 %, flat since round two. For every
item: reproduce the audit's example offline first (see Acceptance), find the real cause in the code, fix the
cause; where my guess of the cause is wrong, fix the real one and say so in the report.

## O0 — function ranges cut short lose calls (do this first; it changes the others' before/after)

Wave N found (see `fix-wave-n-report.md`, concern 1): the cached extraction records `update_task`
(`modules/tasks/public.py`) as lines 569-582 with two calls; its body runs past line 630, where it calls
`_apply_task_patch`. 16 of 226 Python functions on the slice have such a short range (`create_goal` 581 recorded
vs 592, `process_account_deletion` 73 vs 163) — probably functions that cross a chunk boundary. Every call past
the recorded end is missing from the graph, which explains missing effects and checks on update and delete
(audit N4, G4) and the empty free assignment of Task.

Fix after the cache is read, by plain code, without touching `extract.py` or the cached records (a repair step in
the Stage 1 assembly, e.g. `understand.py` / `graph.py`):

1. True end of a function: Python — the last line before the next line at indentation <= the `def` line's
   (skipping blank lines, comments, and continuation lines inside open brackets or strings; decorators belong to
   the next function); TS/JS — the line of the brace that closes the function's opening brace (count braces
   outside strings, template literals and comments; arrow functions with an expression body end at the
   statement end). When the scan is unsure (unbalanced, no opening brace found), keep the recorded end.
   The end is only ever extended, never shortened, and never past the start of the next recorded function at the
   same or lower nesting... except where that function is nested inside (indentation deeper).
2. Calls in the added lines: scan for `name(` and `a.b.name(` tokens outside strings and comments; drop
   keywords, builtins, constructors of known classes stay as type uses; add them to the function's calls in
   source line order with their line. They then go through the normal resolution (imports first).
3. Facts already extracted whose lines fall in the added range and whose owner was found by the "nearest earlier
   function" fallback are unaffected; check that their owner is now the extended function.
4. Report: number of functions extended per language on the slice, calls added, how `calls exact / inferred /
   ambiguous / unknown` moved, and three examples with before/after ends.

Unit tests with small Python and TS samples (nested function, decorator, multi-line signature, string containing
`def`, class method followed by another method, arrow function, template literal with braces).

## O1 — rules of one feature do not sit in the catch-all

134 of 260 rules are in `GEN`; the audit finds 96 of them belong to one feature (tasks 21, goals 10, auth 47,
account deletion 16, preferences 2), e.g. BR-GEN-99/73 (task due-date XOR), BR-GEN-102/103 (update stale
revision), BR-GEN-49 (goal delete detaches tasks), BR-GEN-02/94 (password mismatch, login rate limit).
Rule capability, first match: (1) capability of the use cases whose walk contains the rule's fact, when they all
agree; (2) capability of the functions that use the rule's owner class; (3) capability whose entries lie in the
same component as the rule's file — when exactly one capability has entries there, or one has at least 70 % of
the entries there; (4) capability of the target's entity; else `GEN`. Criterion 3 was removed in wave M because
statements then named operations the rule is not part of: keep that fixed — the "applies to" list and the
statement may name only the use cases of (1) and (2). Also find out why walk-attached rules such as the update
stale-revision rule are not caught by (1) and fix that.

## O2 — one client call, several screens: same provider walk

UC-TAS-04 / UC-TAS-05 (the per-(screen, trigger) split of `PATCH /api/v1/tasks/{}`) have bodies copied from the
list page: no stale-revision check, no write step, no effects; UC-TAS-05 step 4 is raw code. Rule: all use cases
split from one client call share the provider-side walk (steps, exceptions, rules, effects); only trigger, screen,
title and the client-side steps differ. No raw code in a step: a step that cannot be worded from its slots uses
the template sentence.
The audit also finds two wrong triggers: UC-TAS-06 traced to the 409-only "Review current task" button and
UC-GOA-05 to "Load current goal". Find the cause (verb compatibility passed where it should not) and fix it.

## O3 — actor of a web-driven use case

Six auth use cases driven from web screens have the actor "External client"; "External client can end all …
sessions" is on a page. Rule: a use case whose entry is a UI client call (or whose endpoint has a UI caller in the
snapshot) has the human actor of its screen (permission subjects, else the default human actor); "External
client" only for an endpoint with no UI caller. Also: a dependency that is not an access check is not a
precondition ("Requires get auth redis"): only injected guards whose name carries an access word
(`require`, `auth`, `permission`, `role`, `scope`, `owner`, `admin`, `access`, `login`, `current_user`,
`verify`) or that raise 401/403 on their own walk give `auth.permission`.

## O4 — steps and guards inside a branch carry their condition

Create task lists exceptions E6–E8, BR-TAS-07/17/19/23, BR-GEN-71 and test rows 02-05..09 that fire only when a
plan is accepted (a branch on a request field the create form never sets). First cut, no reachability analysis:
a guard, check or effect that lies inside a branch gets the branch's condition text as a qualifier slot
("when <condition>") in its exception, rule statement and test row; exceptions whose qualifier exists are listed
after the unconditional ones. If the walk records give no branch information for cached facts, say so in the
report and do the nearest thing the records allow (e.g. the guard's enclosing function differs from the handler
chain and is called from inside an `if`: use the write-conditional logic of wave M), without changing extraction.
Related (audit N4): update and delete change the goal (`goals/public.py:519-528`, `tasks/public.py:641-655,
833-846`) but the pages are silent, while create hedges with "may". Find why the effect is missed on update and
delete and fix it; the "may" wording stays only for writes that are conditional by the wave M rule.

## O5 — citation of a permission precondition

Every "Requires …" line cites the client wrapper in `api.ts`. Cite the fact that produced it (the guard's
declaration at the handler or router).

## O6 — labels do not cross entities by field name

Task title and goal title are both called "Milestone title" (BR-TAS-15/16, BR-GOA-04/05, BR-GEN-33/34/37); and
"current password 12–128" appears on BR-AUT-06/07/08, the auth feature page and UC-AUT-04 although the class in
use has 1–128 (`core/auth/schemas.py:62`; the 12–128 limit is `core/auth/google_schemas.py:27` and another class).
Rules: (a) a label reaches a schema or entity field only from a UI field bound to that class or entity, or from
the field's own declaration; a label is never shared between two classes because the field names are equal;
without a label the field is named `<Class label> <field words>` ("Task title"); (b) the wave M ownership rule
(merge key `Class.field`) must also hold across files — find where the 12–128 value still joins the 1–128 rule
and fix it; (c) the Inconsistency flag (BR-GOA-03: 0–100 in API, DB and UI, flagged) is raised only when two
layers of the same owner chain give different values.

## Not in this wave

Login details (Origin/CSRF, rate window, backoff), UI recovery flows after a conflict, UI message texts in place
of API errors, lifecycles (wave N, already done before you start — do not undo it).

## Acceptance on the real repository (offline, no model)

Rebuild the Understanding and the functional model for the slice (`tasks,goals,auth,account,en-us`) from the
extraction cache with a stub model — scripts of previous workers are in
`C:/Users/doana/AppData/Local/Temp/claude/s/718778264708/scratchpad/` (`offline_*.py`; the reports
`fix-wave-{k,l,m,n}-report.md` next to this brief say how they ran it). Read the cache or a copy only; never write
to `~/.adalflow/wikicache/understanding`; no docker, no real model. Show before/after:

- O0: `update_task` reaches `_apply_task_patch`; the Task machine's `free_in` names the task-update use cases;
  effects and stale-revision check now on update task and delete task.
- O1: rules per capability; where BR-GEN-99, 102, 49, 02, 94 (by their fact) now sit; how many rules in GEN and
  five that remain there with the reason.
- O2: steps of the two task-update use cases (same provider steps, different triggers); triggers of the use cases
  the audit calls wrong.
- O3: actors of the auth use cases; preconditions of change password.
- O4: exceptions of create task split into unconditional / qualified; effects of update task and delete task.
- O5: the citation of "Requires workspace write" on create task.
- O6: labels of `TaskCreate.title`, `GoalCreate.title`; rules shown on change password that mention length;
  number of Inconsistency flags before/after.

## Verify

- `.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider` — all pass, plus yours.
  Golden: list every difference with its reason before updating exactly those.
- `.venv/Scripts/python -m pytest tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (79 passed).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.

## Report

Write `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-o-report.md`:
status, test summary lines, per item O0–O6 the real cause found and what changed (file:line), the acceptance
figures, changed assertions / golden differences, anything not verified or not done. Final message to the
controller: status, test summary lines, acceptance table, concerns — under 35 lines.
