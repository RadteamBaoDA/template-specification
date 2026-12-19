# Fix wave Y2 — developer wiki v2: clean text after removals, tighter identifier and call checks

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-y-report.md`, and the audit `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice4.md` (it lists every broken-text spot, false removal and remaining wrong statement with page:line; pages are in `…/umwelt-os/slice4-design_pages/`).

Scope: only `deepwiki-open/api/services/wiki/understanding/page_checks.py`, `validate.py`, `writer.py`, `engine_v2.py` and tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y2.py`. Another worker is editing `fn_*.py`, `reach.py`, `guards.py`, `parsers.py`, `ui_errors.py` right now: do not touch them. Do not touch `content.py`, `structure.py`, `prompts.py`. No git commit/stash/checkout/reset. Never read `.env`. No subagents. Rules must be general (no names of the analysed repository in code).

## IN (each with a test that fails without the change)
1. Tidy after removal (one function run after all removing checks): a citation / "Sources:" fragment left with no sentence before it in its paragraph or list item is removed; a list item or paragraph left empty is removed; a table row with an empty first cell or all cells empty is removed, and a table left with no data row is removed with its lead-in line; a heading whose section has no content left is removed (except the page's H1); a sentence cut in the middle (removal must work on whole sentences: fix the cutter so it never leaves a fragment — reproduce each of the 9 broken spots of the audit as a test input where you can find the original text shape).
2. Two-segment dotted names in code spans (`a.b`): accepted only when the repository contains `a.b` as written, OR `b` is a known attribute/method/field of something named `a` (or of the class of a variable named `a`), OR it is a file name / module path that exists. Today both words existing anywhere is enough. Test: an invented `goals.enabled` style name is removed; real `obj.attr`, `module.func`, `file.ext` are kept.
3. Call-pair check: a sentence that names two known functions `f` and `g` in code spans joined by a call verb ("calls", "uses", "invokes", "delegates to", "relies on", "through", "via") is removed when `g`'s name does not occur in the body text of `f`, nor in the body of any function whose name occurs in `f`'s body (two levels, by text, using the function line ranges of the understanding model; if either range is unknown: keep the sentence). Test both directions and the unknown-range case.
4. Meta sentences: add the phrasings the audit lists as escaped; keep the code-span guard.
5. Removal log: every removed unit is recorded (page, check name, the removed text) in the run report under `removed_units` so false removals can be audited. Cap 500 entries.

## Done when
- From the clone root `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (baseline 586; failures in `fn_*`/`reach` tests caused by the other worker are reported, not fixed).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` empty.
- Offline replay of the checks on the 15 pages of `slice4-design_pages/`: units removed per check with the text of each, and for each of the audit's 9 broken spots: fixed or not.

Write `fix-wave-y2-report.md` EARLY and keep it updated. Return only: status, one-line test summary, concerns.
