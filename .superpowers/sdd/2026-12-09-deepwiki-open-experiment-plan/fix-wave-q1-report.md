# Fix wave Q1 report

Status: DONE_WITH_CONCERNS (A, B, C and both small items done; see limits).

Tests: `tests/backend/understanding` + `services` + `routers` + `schemas` together: `517 passed` (79 of those are the
services/routers/schemas suites; the rest includes my 14 new tests in `test_und_fixwave_q1.py` and the other worker's
new tests). `git diff --stat HEAD -- content.py structure.py prompts.py`: empty. No CR bytes in new/edited files.

## New / edited files
New: `reach.py` (A), `actors.py` (B), `ui_errors.py` (C), `tests/.../test_und_fixwave_q1.py`.
Edited: `fn_usecases.py`, `fn_pages.py`, `fn_matrix.py`, `brief.py`, `labels.py` (new `fact_for_key`). `graph.py`,
`parsers.py`, `guards.py` unchanged (guard source reading is reused as is).

## A. Reachability by call argument (replaces the wave P heuristic)
Cause of the audit's wrong hiding: `_internal_check` (depth >= 2 and >= 3 entries) hid every helper guard that had a
message. Removed (`INTERNAL_MIN_*`, `_ACCESS_WORDS`, `_Ctx.fn_entries`).
Change:
- `reach.py` `Reach`: per walk, from the followed call edges, binds a callee parameter to the argument at every call
  site (positional/keyword against the signature read with `ast`; omitted = the default; literal None/False/0/empty;
  list/tuple/set literal = known size; `f(p=p)` pass-through followed to the entry; entry handlers and differing call
  sites = not decided). A condition (guard cond from `guards.guard_form`, or an enclosing `if`/`elif` header, by
  indentation) is evaluated three-valued (`or`/`and`/`not`, comparisons, `len(p)`, `len(set(p))`); only a proven
  False drops the fact, or the call (and, when all calls into a function are dead, the function).
- `fn_usecases._walk_events` returns the filtered walk plus `dropped` {fact id: proof}; `_build` skips dropped facts in
  steps/exceptions/`uc.rules`; new `UseCase.unreachable` lists them with the proof (call site + argument).
- `_internal_check(rule, ev)` (fn_usecases): only a guard with no message, no error code, no HTTP status and either
  `form == hold` (assert/require) or an invariant exception type (RuntimeError, AssertionError, ValueError, Exception)
  and not authorization class. Domain exceptions without text (GoalMissing, TaskMissing) stay exceptions.
Slice results (exceptions before -> after; cap of 15 per use case still applies):
- UC-TAS-02 create task 5 -> 7: back BR-TAS-25, 29, 30, 50; dropped by rule 1: BR-TAS-36 and BR-TAS-23 plus the lookup
  read (`modules/tasks/public.py:462`, `idempotency_key` omitted, default None, so `if idempotency_key is not None:`
  never runs) and BR-GEN-56 (`goals/public.py:511`, `linked_task_completion(session, [task_id], ...)`: one-element wrap
  cannot fail `len(task_ids) > 100 or len(set(task_ids)) != len(task_ids)`). No idempotency step any more (steps
  S5-S6 gone). Internal: none.
- UC-TAS-03/04/05: 4 -> 8, 11 -> 15, 11 -> 15; +BR-TAS-25, 29, 30, 50; BR-GEN-56 dropped by the same call site.
- UC-TAS-01 accept plan 15 -> 15: +BR-GEN-72, but BR-TAS-36 (really live there: key is a tuple of non-literals) is cut
  by `MAX_EXCEPTIONS`; unchanged cap behaviour.
- UC-GOA-02/03: +BR-GEN-72 (404 goal not found, a domain exception without text stays an exception); UC-GOA-03,
  GOA-04, GOA-05 also +BR-GEN-56 (argument is derived, not decided).
- UC-AUT-10 change password 4 -> 6: +BR-GEN-42 (401 `Authentication required`, `routes.py:487-492`) and BR-GEN-55.
- Two-goal lock/reconcile guards BR-TAS-29 (`lock_owned_goal_links(ids)`, `ids = sorted({...})`) and BR-TAS-30
  (`reconcile_task_milestone(..., goals, ...)`, `goals` returned by a helper): the argument is a derived value, so
  not decided, so they are exceptions again, as the default rule says. BR-GEN-56 as above: dropped on create/delete/
  mark/update (one-element wrap) but not on goal use cases.
- Internal by rule 3 on the slice: UC-ACC-05 only (BR-ACC-12, 25, 31, 32, 36: `ValueError`/`RuntimeError` without
  text in the deletion worker). Dropped by rule 1 elsewhere: UC-AUT-01 BR-GEN-45 (`check_csrf=False` at
  `routes.py:562`).
- Side effect: more exceptions reach the cap of 15 (UC-AUT-02 loses BR-AUT-29/31 to the cap; "+N more" note as before).

## B. Actors
Cause: `_actors` only distinguished "endpoint with/without UI caller". New `actors.py` `ActorClassifier.of`: roles
(permission subjects that are not identifiers; `require_account_write` is a dependency, not a role) first; then access
guard in the walk (`auth.permission` dependency, or a guard message like "Authentication required") ->
"Signed-in user" / "User with <action words> access"; then cookie/CSRF/Origin/session-token read on a UI-driven
endpoint or in a repo with screens -> "Visitor"; then "External client"; UI entry with nothing -> "User (not determined)".
`fn_usecases._actors` uses it; permission precondition lists real roles only. `brief._actors`/`_actors_for` create and
assign the same names (External client only where some endpoint classifies so; "User" only for undetermined UI entries),
so "Who Uses It" follows. `ANY_USER` ("Any authenticated user" for `auth.filter`) is gone (no test pinned it).
Slice before -> after: AUT-09 External client -> User with account write access; ACC-04 -> Signed-in user; ACC-02,
AUTH-01 -> Visitor; ACC-03, AUT-01, AUT-02, AUT-03, AUTH-02 -> Signed-in user; AUT-04/06/07/08 -> User with account write
access; AUT-05 login, OWN-01 setup -> Visitor; OWN-02 stays External client; ACC-01 `require_account_write` -> User with
account write access; GOA-01/02/03, TAS-01..05, AUT-10: User (not determined) -> User with workspace write access (AUT-10:
account write); GOA-04/05, TAS-06 -> User with workspace observer read access; OTH-01/02 unchanged; ACC-05 Timer.
Where "External client" reaches titles/goals (path found): `fn_phrase._render_phrase` (line ~677) puts `actors="..."` into
the title/goal prompt, and `fn_phrase._vocab` (line ~369) allows every Brief actor name as a "role" token, so the model's
title ("Issue a CSRF token to an external client") passes the leak check. Not my file: see needed from the other side.

## C. UI text of an error
`ui_errors.py` + `fn_usecases._with_ui_texts`: UI files = screen file, action file, UI functions of the walk, plus one
import level; per guard/validation exception, needles in order: error-code literals (from the guard's source lines,
including `UPPER_CONST` dicts), message literals, HTTP status (`status_code=`/`HTTPException(409` on the guard's lines, or
the status of the error-mapping fact for its exception type) matched as `status === N`, `case N:`, `[..N..].includes(`.
Key: forward-first within 6 lines, `t('k')` or a quoted key string, only if the catalogue (`labels.fact_for_key`) has it;
two different keys at the same place = no match. New `UCException.ui_text/ui_key/ui_evidence`. `fn_pages`: line gets
`Shown to the user as: "<text>".` plus citations (client line, catalogue file); `fn_matrix`: expected result uses it.
Slice: 1 of 181 exceptions has a `ui_text`: UC-AUT-10 E1 BR-GEN-70 "Too many authentication attempts" (429) ->
`password.tooMany` "Too many attempts. Wait a minute and try again." (`change-password-dialog.tsx:50`, `account.json`).
Ten examples are not available; there is one. Not covered, and why:
- Stale-revision 409 on update task: `task-form.tsx:265` sets `conflict = ... status === 409`, the text
  `task.conflictDraftRetained` is rendered 120 lines away (146); the 409 line's own window only holds the fallback keys
  `task.ownerMissing` / `task.writeFailed` (ambiguous, no guess). The guards (BR-TAS-43/44) raise a domain exception whose
  status is set in a router mapping.
- Current password incorrect: `change-password-dialog.tsx:52-53` has it (`password_incorrect` -> `password.incorrect`), but the
  server raise `routes.py:671` (`detail=_PASSWORD_INCORRECT`) has no guard fact in the extraction, so no exception exists.
- Delete confirmation: `task-detail.tsx:297` (`status === 409`) and the key at 180 are 117 lines apart; same for goals.
- 401/403/409 in the shared client (`api-failure-key.ts`) map to `'unauthorized'` etc. and the catalogue key sits ten
  lines further in a map: out of the 6-line window.

## Small items
- UC-GOA-01 step 4 "tasks that do not exist yet": step 4 is the BR-GOA-09 check (`goals/public.py:548-549`). No template
  or slot in my files says it; the words come from the model rephrasing "A new goal cannot link tasks before it exists"
  in `fn_phrase` (not mine). Needed from the other side.
- Lifecycle States: the one citation run after the last bullet is built in code (and was present in slice12 and in the
  offline pages: e.g. Task `cancelled [types.ts:4-4]`). Made it never empty (`fn_pages.lifecycle_page`: falls back to the
  entity citation when neither state nor transition evidence exists).

## Changed assertions
- `test_und_fixwave_m.py::test_m8_requires_precondition_and_matrix_unchanged`: actors `["External client"]` ->
  `["User with workspace write access"]` (B1 rule 2).
- `test_und_fixwave_p.py::test_p4_deep_guard_shared_by_three_entries_is_an_internal_check_not_an_exception`: depth/entry
  heuristic removed; now asserts `internal_checks == []` and all three guards are exceptions.
- `test_und_fixwave_p.py::test_access_rejection_is_never_an_internal_check`: `_ACCESS_WORDS` is gone; now tests
  `_internal_check` (authorization class never internal, bare ValueError internal).
No golden file changed.

## Not verified / not done
- Real-model wording of the new actor names and of the "Shown to the user as" line; Python 3.11 f-string rule checked by
  inspection only.
- Reach is Python-only (`ast`); TypeScript guards are always "not decided". `else` of a true test, early returns and loops
  give no verdict.
- Binding uses all followed call sites of the walk; a function called from a loop or via a variable callee is not seen.
- BR-GEN-56 on goal queries (GOA-04/05) is now an exception; a person cannot trigger it with a UI path, but the rule says
  "not decided" so it stays; owner may want an argument rule for `[..]` built by a comprehension.

## Needed from the other side (fn_phrase.py)
1. Title/goal prompt: do not pass `actors=` (or the actor name) unless it is a role from a permission fact; add
   `actors.GENERIC_ACTORS` (importable) to the leak check so titles/goals containing "external client", "visitor",
   "signed-in user" are rejected; remove Brief generic actors from `_vocab` roles.
2. Step/guard wording for UC-GOA-01 step 4 must keep "any task link is rejected" (no "tasks that do not exist yet").
3. Step phrase templates for the new actor names read fine as `{actor} calls ...`; "User with account write access calls"
   may want "A user with ...": owner's call.
