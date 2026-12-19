# Fix wave Q1 — which rejections a use case can meet; actors; UI texts of errors

Read `fix-wave-q-common.md` (same folder) first. Your files: `fn_usecases.py`, `fn_pages.py`, `fn_matrix.py`,
`graph.py`, `parsers.py`, `labels.py`, `brief.py`, `guards.py`, new modules you add. Not yours: `fn_phrase.py`,
`fn_rules.py`, `rollup.py`, `llm.py`. Tests: `tests/backend/understanding/test_und_fixwave_q1.py`.
Report: `fix-wave-q1-report.md` (same folder).

## A — a guard is hidden only when the entry cannot reach it (replaces the wave P "internal check" heuristic)

Audit: the "Internal checks" line hides rejections a user can trigger — BR-TAS-50 "Goal link is missing or
foreign" on create/update/mark task (the goal field is free text: `task-form.tsx:62,209`;
`modules/goals/public.py:449-450`), BR-GEN-72 (404 goal not found) on update goal and accept plan, the 401 on
change password (`core/auth/routes.py:487-492`). And create task steps 5-6 show idempotency checks that never run
on create (`modules/tasks/public.py:462-464`: the caller passes no idempotency key).

New rule, per (use case, guard), decided along the call chain from the entry to the guard's function:

1. **Unreachable by argument** — the guard (or the branch it sits in) tests a parameter `p` of its function, and
   on this walk's call site the argument for `p` is: omitted with a default that makes the test false; a literal
   `None`/`False`/`0`/empty; or for a size test (`len(p) > N`, `len(p) < N`) a list/tuple/set literal or a
   one-element wrap (`[x]`, `(x,)`, `{x}`) whose size fails the test. Then the guard, and every step/effect
   inside a branch `if p:` / `if p is not None:` with such an argument, is dropped from this use case (no
   exception, no step, no test row, not listed). Argument binding: positional and keyword arguments against the
   callee's signature read from source; one level of pass-through (`f(p=p)` where the caller's `p` is itself bound
   by its caller) is followed up to the entry. Anything else is "not decided".
2. **Not decided** — the guard is an exception of the use case (with its branch qualifier from wave O when it has
   one). This is the default. The depth-and-entries heuristic of wave P no longer hides anything.
3. **Internal check** — only a guard with no message, no error code and no HTTP-status outcome (a bare
   `assert`, an invariant `raise RuntimeError`/`AssertionError`/`ValueError()` without text) that is not decided
   by 1 keeps the "Internal checks: <rule ids>" line. Access guards and validations are never internal (as now).

Report per use case of tasks, goals and change password: exceptions before/after, dropped by rule 1 (with the
call site and the argument that proves it), internal by rule 3. The audit's examples must come out right:
BR-TAS-50 and BR-GEN-72 are exceptions again; the 401 on change password is an exception; create task has no
idempotency step; say what happens to the two-goal lock/reconcile guards and the "more than 100 ids" lookup guard
(`modules/tasks/public.py:377,583-588,803-805`) and why.

## B — actors

Audit: "External client" is the actor of web-driven auth use cases (title and goal of UC-AUT-05, the auth feature
page, the overview); elsewhere "User (not determined)". Rules:

1. Actor of a use case, first match: permission subjects that are roles; else, when the handler chain has an
   access guard (FA-SIG-07 style dependency, session/cookie/CSRF check): "Signed-in user", or
   "User with <subject>" when the guard's subject words say more than sign-in ("workspace write" ->
   "User with workspace write access"); else, when the endpoint is reached from a UI screen or the repository has
   UI screens and the handler reads a cookie/session/CSRF/Origin: "Visitor" (not signed in: login, setup,
   recovery); else for an endpoint with no UI caller and no browser-style check: "External client".
   "User (not determined)" remains only for a UI entry with no handler-side information at all.
2. The actor name never enters a title or a goal sentence unless it is a role name from a permission fact; fix
   where "External client" got into titles/goals/feature and overview text (find the path it takes).

Report: actors of every use case on the slice before/after.

## C — what the user sees for an error

Audit: pages quote API messages or error codes where the user sees a UI text (conflict handling, change
password "The current password is incorrect.", delete confirm). The client maps error codes or keys to locale
texts. Rule, plain code, no model: for an exception of a use case that has an error code or a message, look in
the UI files of the use case's screens and of the client modules they import (one level) for the code literal or
the message literal; when found, take the translation key used within 6 lines of it (`t('…')`, a key string in
a map such as `ownerFailureKey`/`errorKeys`, `message: '…'`), resolve it through the wave G catalogue lookup
(`text_for_key` with the file's namespaces), and attach `ui_text` + its evidence to the exception. Also map by
HTTP status when the client switches on status (`case 409:` / `status === 409` within 6 lines of a key).
Rendering (fn_pages.py): the exception line gets `Shown to the user as: "<text>".` after its statement, cited
with the catalogue key's file; the test scenario's expected result uses the UI text when present.
No match: nothing is added (never guess by word similarity).

Report: number of exceptions on the slice with a `ui_text`, ten examples (exception, code/message, key, text),
and whether the stale-revision conflict on update task, the current-password error and the delete confirmation
are covered; if not, what the client code does instead (so the spec can name the limit).

## Small, same files

- `UC-GOA-01` step 4 says "tasks that do not exist yet" where any task link is rejected
  (`modules/goals/public.py:548-549`); find which slot or template produces it and fix the cause if it is in your
  files, else report it.
- Lifecycle States list lost its per-state citations entirely in the last wave (one citation run after the last
  bullet was intended): the run must still be there.
