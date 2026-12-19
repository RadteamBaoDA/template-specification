# Fix wave S — follow-ups of wave Q: missed guards, UI text of errors, actor words, exception cap

Read `fix-wave-q-common.md` (same folder) first; its rules apply, except: you are the only worker on your files
now. Your files: `fn_phrase.py`, `fn_usecases.py`, `fn_pages.py`, `ui_errors.py`, `actors.py`, `reach.py`,
`parsers.py`, `guards.py`, `understand.py`, new modules. Another worker is editing `validate.py`, `writer.py`,
`generated.py`, `context.py`, `engine_v2.py`: do not edit those. Tests:
`tests/backend/understanding/test_und_fixwave_s.py`. Report: `fix-wave-s-report.md` (same folder). Read
`fix-wave-q1-report.md` and `fix-wave-q2-report.md` first: they describe the code you build on. Suite before you
start: 517 passed (understanding + services + routers + schemas together).

## S1 — guards the extraction missed (plain-code sniffer)

The change-password use case has no "current password is incorrect" exception because the extraction has no
guard fact for the raise at `core/auth/routes.py:671` (403, "The current password is incorrect."). Add a sniffer
next to the write sniffers in `parsers.py` (same inferred-fact conventions, key `guard:<path>:<line>`, enclosing
function by the repaired ranges): Python `if <cond>:` whose block (same indentation block, up to 6 lines) raises
or returns an error — `raise HTTPException(status_code=<4xx/5xx>, detail=<string or f-string>)`,
`raise <Name>(<string>)`, `raise <Name>` (bare), `abort(<code>, <string>)`,
`return JSONResponse(status_code=<4xx>, …)`; TS/JS `if (<cond>) { throw new <Name>(<string>) }` and
`if (<cond>) return <error call>`. Fact kind `rule.guard` with `condition_text` = the source condition,
`message` = the string literal when there is one, `status` when given, lines = the `if` line to the raise line.
Skip when an extracted `rule.guard` fact already overlaps those lines (line-range overlap in the same file).
Cap 30 added guards per file; count added facts in the stats (`guards_sniffed`).
Report: guards added on the slice (count, per file), that `routes.py:671` is now an exception of change
password, five examples, and how rule counts per capability moved (so we see the size of the effect);
any false positive seen.

## S2 — UI text of an error: follow the status flag

Q1 found 1 of 181 exceptions with a UI text: the client tests `status === 409` (or an error code) and stores a
boolean/state far from the place that shows the text. Extend `ui_errors.py`, plain code:
- when the status/code test assigns or sets a name (`const isConflict = status === 409`,
  `setConflict(true)` inside the `if`, `setError('stale')`, `state.kind = 'conflict'`), follow that name in the
  same file (and, for a prop passed to a child component rendered in that file, in the child's file — one hop):
  translation keys used within 6 lines of a read of that name (`{conflict && …t('…')}`, `if (conflict)`,
  `kind === 'conflict'`) are the UI texts of that error (at most 3, in source order);
- error-key helpers: a function in the screen's client modules that maps an error to a key
  (`switch (status)` / `if (code === '…') return '…Key'` / object map) — the returned key string is the text key
  for that status/code;
- keep "no match: nothing".
Report: exceptions with a UI text before/after on the slice; whether the stale-revision conflict on update task
(form, list, detail), the delete confirmation and the current-password error (after S1) are covered, with the
keys and texts found; false matches seen.

## S3 — generic actor words stay out of titles and goals

Q1 traced "External client" in titles/goals to `fn_phrase.py`: `_render_phrase` passes `actors=` into the
title/goal prompt and `_vocab` allows every Brief actor name as a role token. Rule: the title/goal prompt gets
actor names only when they are role names from a permission fact; titles and goals containing a generic actor
word (`actors.GENERIC_ACTORS`: Signed-in user, Visitor, External client, User (not determined), User with …
access) fall back to the code-built title/goal. Step and exception sentences may still name the actor.

## S4 — exception cap

`MAX_EXCEPTIONS` 15 now cuts live exceptions (BR-TAS-36 on accept plan, BR-AUT-29/31). Raise to 25; order stays
unqualified first, then branch-qualified; when the cap still cuts, the page line "N further checks are listed in
the rule catalogue" must name the count (check that it does).

## S5 — a check step's wording follows the guard's direction

UC-GOA-01 step 4 says the system checks "tasks that do not exist yet" where the code rejects any task link
(`modules/goals/public.py:548-549`). Check steps and exception sentences of use cases are worded by the use-case
phrasing call from a recorded condition; give that call, for each check step and exception that comes from a
guard, the same direction-fixed condition that wave P gives the rule phrasing (`guards.py`: source condition +
"rejected when this is true"), and when the guard's rule already has a worded statement (rules are phrased
before use cases — verify the order; if they are not, say so), reuse it: exception sentence = the rule's
statement; check step sentence = `The system checks that the request is not rejected: <rule statement>` is too
clumsy — use the template `The system rejects the request when <rule clause>.` only for exceptions, and for
check steps `The system verifies <subject label>.` unless the model's sentence passes the slot check AND the
guard is `reject`-form with the source condition shown. Keep it small: the goal is that no check step states a
condition with the wrong direction.

Order if you run short: S1, S2, S3, S4, S5.
