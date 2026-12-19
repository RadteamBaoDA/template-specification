# Fix wave X1 — functional wiki: reachability, schema order, remaps

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, then `fix-wave-x-diagnosis.md` sections A1, A2, A3, B1, B2, B3, B4, B5 and D (items 29 and 33 only). The diagnosis names file:function, the code shape and the exact rule for each item. This brief only rules what is IN, with the controller's decisions where the diagnosis left a choice. All rules must stay general: no name, message or path of the analysed repository in the code (tests may use fixtures shaped like it).

Scope: `deepwiki-open/api/services/wiki/understanding/` and `deepwiki-open/tests/backend/understanding/` (new tests in `test_und_fixwave_x1.py`). Do not touch `content.py`, `structure.py`, `prompts.py`. Do not touch the v2 files of wave Y (`engine_v2.py`, `writer.py`, `page_checks.py`, `validate.py`, `brief.py`, `context.py`, `model.py`) except to read. Keep `no_html(_replacement(...))` in `fn_pages.py` and every `html.escape` in `fn_mock.py`. No git commit/stash/checkout/reset. Never read `.env`. No subagents.

## IN (each needs at least one test that fails without the change)
1. A1-a + A2: size bound from the request schema field constraint (`Field(max_length=…)`, `max_items`, `conlist`) at the framework boundary, flowing through attribute access, call arguments, comprehensions (at most one element per source element), loop-append, and `dict.fromkeys`/`set` dedupe; BoolOp join so `len(x) > N or len(set(x)) != len(x)` is unreachable when both disjuncts are. (Items 18, 19, 20, 50.)
2. Stored-data checks (controller's ruling, replaces the "large" DB-CHECK proposal A1-b and covers R3 and items 41-44): when every value the guard's condition tests is derived only from attributes of a row loaded from storage on this walk (no request-derived value, no time/random source), the row is NOT an exception a user triggers by input. It is kept, but in a separate table "Consistency checks on stored data" on the use-case page (When · Result · Rule), left out of the sequence diagram break arms, the feature-page exception summaries and the test scenarios. If the origin of any tested value is not proven, the row stays a normal exception.
3. A3 (items 60, R4): the fallback label from the diagnosis: the later row gets "Normally pre-empted by E<n>" in its When cell and is left out of test scenarios. Not dropped.
4. B1a: validator-method guards belong to their class (`fact_classes`). B1b: the cheap fallback (merge the inner guard into the outer validator's row, keep its evidence as "also checked later at <cite>"); no data-flow version.
5. B2: `hasattr(x, "m")` treated as true under the stated condition, so the Remap applies (items 30, 34).
6. B3: the Remap is carried into the step slot, and into the rule catalogue / feature rule list when all use-case rows of that rule agree (items 39, 49).
7. B4: app-level exception handler resolution as in the diagnosis (decorators and `add_exception_handler`, MRO order, literal `JSONResponse`, framework default 500 marked "framework default"; no verdict when apps disagree). UI text: the cheap version only (one text via the helper's fallback key), else empty. (Item 61.)
8. B5: a handler that neither raises nor reads the exception variable is a Swallow (UC-ACC-03).
9. D-29: failure-path actions are not main-flow steps: early-return dominance + per-edge handler verdict as in the diagnosis. If the full rule proves too large, implement the dominance part and report what is left.
10. D-33: by-name `on_walk` requires `f.fn` on the walk.

## Done when
- From the clone root `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (baseline 586).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` empty; `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` = 1.
- Offline replay on the slice (cached extraction, stub model; use the same replay entry earlier wave reports used — see `fix-wave-w-report.md`): for each audit item 18, 19, 20, 21, 23, 30, 33, 34, 39, 41-44, 49, 50, 59, 60, 61, R3, R4 and UC-ACC-03 state FIXED / LABELLED / NOT with the new page text; list every exception row that disappeared or moved (so the controller can check for false removals).

Write `fix-wave-x1-report.md` EARLY and update it as you go (an interruption must not lose it): status, files changed, tests, the item table, deviations, concerns. Return only: status, one-line test summary, concerns.
