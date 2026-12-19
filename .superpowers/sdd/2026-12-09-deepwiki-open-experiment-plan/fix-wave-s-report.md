# Fix wave S report

Status: DONE_WITH_CONCERNS (S1-S5 done; S5 and S3 not tried with a real model).

Tests: `tests/backend/understanding` 461 passed (includes the other worker's new tests); `services routers schemas` 79 passed;
new `test_und_fixwave_s.py` 8 passed. `git diff --stat HEAD -- content.py structure.py prompts.py`: empty. No CR / BS bytes in edited files.
(Mid-wave the other worker's `page_checks.py` had a syntax error for a minute; gone on rerun.)

## Files
Edited: `parsers.py` (`sniff_guards`), `understand.py` (call + stat `guards_sniffed`), `ui_errors.py`, `actors.py`
(`is_generic_actor`, `mentions_generic_actor`), `fn_phrase.py`, `fn_usecases.py`. New test: `test_und_fixwave_s.py`.
Not touched: validate/writer/generated/context/engine_v2/engine_functional.

## S1 guard sniffer
`parsers.sniff_guards`: `if/elif <cond>` (Python, multi-line conditions via `guards._balanced_cond`; TS `if (c) {` and one-line
`if (c) return err(...)`) whose direct block (<= 6 lines, children at the first block indent, multi-line calls joined) holds
`raise HTTPException(status 4xx/5xx, detail=...)`, `raise Name("..")`, `raise Name`, `abort(code, "..")`, `return JSONResponse(status 4xx)`,
TS `throw new Name("..")`, `return <error-ish call>(...)`. Message: literal, f-string, or a module constant (`NAME = "x"` or
`NAME = {"message": "x", ...}`; leading `_` allowed). Fact `rule.guard`, conf inferred, key `guard:<path>:<line>`, lines = `if` line..raise end,
fn by repaired ranges, attrs condition_text/message/status/exception_type/outcome. Skipped: overlap with an extracted `rule.guard` in the same file,
status < 400, AttributeError/ImportError/NotImplementedError/StopIteration/KeyError (plumbing), cap 30 per file.
Real cause check: the raise at `routes.py:671` has `detail=_PASSWORD_INCORRECT`, a dict constant (not a string literal as the brief said); handled.
Slice: 31 guards added (goals/schemas.py 14, tasks/schemas.py 7, auth/routes.py 7, auth/public.py 1, auth/recovery.py 1, tasks/public.py 1); stat `guards_sniffed` = 31.
- `routes.py:670-671` is now UC-AUT-10 E10 BR-AUT-25 "Password is incorrect" (403), with UI text (see S2).
- Examples: routes.py:279 owner already configured (409); 311 Origin not allowed (403); 315 CSRF token invalid (403); 519/524 Authentication required (401);
  437 "Authentication state changed; retry the request" (409); goals/schemas.py:57 "entity_ids must contain unique IDs"; tasks/schemas.py:76 "due_date and due_at are mutually exclusive".
- Effect (slice, stub model): rules 261 -> 289 (validation 224 -> 252; state/calculation/integrity unchanged); use-case exceptions 181 -> 223
  (UC-AUT-10 6 -> 11; the extra ones are guards on the shared auth path: 401, 409, 403 CSRF/Origin, email identifier).
- False positives seen: none wrong in kind; pydantic `ValueError` validators in schemas files are real rules but now arrive as "validation"-class guards
  with no subjects (class not authorization); AUT-10 also lists "Invalid email identifier" (walk reaches the login helper; pre-existing walk).

## S2 UI text via flag
`ui_errors._follow` runs when a status/code needle hit has no unambiguous key in its window: names assigned at the hit
(`const x =`, `setX(arg)` except null/false/empty, `obj.f = 'lit'`) are followed in the file, in the child component given as `<Tag prop={name}>` (one hop, in
the UI files), and returned literals (`return 'conflict'`) via a `value: 'key'` map; reads count only as conditions (`name ?`, `name &&`, `!name`, `=== 'v'`,
`if (..name..)`), not `prop={name}` or `name.field`. Keys: the `then` part of a ternary (never the else branch); `name && (` only on its own line; at most 3, source order.
The old rule "two keys at the same place = nothing" now falls through to the follow instead of ending the search.
`fn_usecases._with_ui_texts`: when a use case knows no screen (UI files only `api.ts`), the files that call its client function are added (one hop).
Also `ui_errors.markers` now sees `_UPPER` constants (`_PASSWORD_INCORRECT`).
Slice: exceptions with a UI text 1 of 181 -> 11 of 223.
- Stale revision on update task (form): covered, BR-TAS-43/44 -> `task.conflictDraftRetained` "This task changed elsewhere. Your draft is retained; ..." (task-form.tsx:146).
- Delete confirmation: task (UC-TAS-03) -> `task.deleteConflict` "Task revision is stale; no deletion was replayed."; goal (UC-GOA-02) -> `goal.deleteConflict`.
- Current password incorrect: UC-AUT-10 E10 -> `password.incorrect` "The current password is incorrect." (after S1); E1 `password.tooMany`.
- Not covered: update/mark from the task LIST (UC-TAS-04): `conflictedTask && (` shows a panel; its key sits lines below (button `reviewCurrentTask` is a label, not the error), left empty on purpose.
- False/loose matches: status-level, so any 409 guard gets the conflict text: UC-TAS-03 BR-TAS-46 (revision counter exhausted) -> "revision is stale";
  UC-TAS-05 BR-TAS-46 likewise; UC-TAS-01 BR-TAS-23 (accepted task id occupied) -> `proposal.conflict` "Goal revision conflict..."; UC-GOA-02 BR-GOA-10 -> delete conflict.
  Same-status = same text is how the client works; owner may want these four dropped by hand.

## S3 generic actor words
`fn_phrase._actors_attr`: title/goal prompt gets `actors=` only for non-generic names (attribute omitted otherwise); `_vocab` roles drop generic Brief actors;
title and goal that `mentions_generic_actor` (Signed-in user, Visitor, External client, User (not determined), Any authenticated user, User with .. access)
fall back to the code title/goal. Step/exception sentences may still name the actor (no longer a role token to guard).

## S4 exception cap
`MAX_EXCEPTIONS` 15 -> 25. Slice max is 22 (UC-AUT-02), nothing is cut now. Order unchanged (unqualified first). The cut note is `+N more in the rule catalogue`
(names the count; pinned by `test_und_fn_pages.py`), shown as an Open Question line; wording kept.

## S5 direction of check steps
Order verified: `engine_functional` calls `phrase_rules` before `phrase_use_case`. `phrase_rules` now fills `UseCase.rule_info` (excluded from dumps) with the guard rule's
statement/form/condition. `phrase_use_case`: a guard exception uses the rule statement verbatim (P2 direction-fixed, includes the branch `when`); a guard check step
keeps the model sentence only if the rule form is `reject` and the sentence says it rejects (reject/refuse/deny/fail/cannot/must not/not allowed/block), else the template
(`check` with the message, or new `check_verify` "The system verifies <subject words>." when there is no message; vi added). Prompt slot `rejected_when=<source condition>` for reject-form checks.
Offline stub: UC-GOA-01 step 4 reads "...does not break this rule: A new goal cannot link tasks before it exists." (the message, not a condition); no step states a condition.

## Changed assertions
None.

## Not verified / notes
- No real model: S3 title/goal fallback and the S5 model-sentence filter were tested by unit tests and the stub run only.
- Sniffer is line based: `else:` branches, `match` arms, guards in nested functions of lambdas, and handlers raised inside `except` blocks without `if` are not seen.
- `rule_info` is set by `phrase_rules`; a caller that phrases use cases without it gets the old behaviour (no change).
## Needed from the other side
Nothing.
