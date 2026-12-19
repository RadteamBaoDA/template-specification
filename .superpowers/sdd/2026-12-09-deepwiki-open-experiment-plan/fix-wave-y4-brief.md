# Fix wave Y4 — developer wiki v2: truncated writer output, leaked fact-key prefixes

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-y3-report.md` (items 2, 3 and the table rows 8-12, 33).

Scope: only `writer.py`, `engine_v2.py`, `page_checks.py`, `validate.py` under `deepwiki-open/api/services/wiki/understanding/` (and the LLM client wrapper of the package ONLY if the stop reason is not yet returned to the writer — say so in the report) and tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y4.py`. Another worker edits `fn_*.py`, `reach.py`, `catches.py`, `graph.py`, `parsers.py`, `ui_errors.py`: do not touch. Not `content.py`, `structure.py`, `prompts.py`. No git commit/stash/checkout/reset. Never read `.env`. No subagents. See every new test fail before the change.

## IN
1. Truncated output (controller's ruling). When a writer call (write.section, write.page, write.purpose, repair) ends because of the output limit:
   a. one continuation call: same system text, user text = "Continue exactly where this text stops. Do not repeat anything. Finish the section." + the last 1,500 characters of the output; the continuation prompt obeys the same 8,000-token cap; its output is appended (join without duplicating an overlapping prefix of up to 200 characters). At most one continuation per call; metered under `write.continue`.
   b. after that (or when the stop reason is unknown and the text does not end with sentence punctuation, a table row end `|`, a closed code fence or a citation), cut the text back by code to the last complete unit: a full sentence, a full list item, a full table row, a closed fence (an open fence is removed whole). Never keep an unfinished tail. Count such cuts in the run report (`truncated_tails`).
   c. `writer._guarded` must not keep a retry output that is still unfinished without applying (b).
2. Leaked fact-kind prefixes. A code span of the form `<kind>:<rest>` where `<kind>` is one of the model's own fact kinds (take the list from the understanding model, e.g. `ui.action`, `table`, `rule.guard` — do not hard-code beyond what the model defines) is rewritten to `<rest>` in the page text before the identifier check; `<rest>` is then checked as usual (so "`ui.action:onConfirm` in `goal-detail.tsx` calls goal deletion" becomes "`onConfirm` in …" and is kept when `onConfirm` exists). A span that is only an internal id with no real name left (e.g. `table:http_endpoints`) keeps today's behaviour (unit removed).
3. In the writer's fact block, do not show the kind prefix glued to the name in a way the model can copy as one token: render facts as "kind | name | …" columns (check the current rendering first; if it is already so, say so and skip).

## Done when
- From the clone root `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (baseline 671 plus whatever the other worker added; its transient failures: report, do not fix).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` empty.
- Extraction cache keys unchanged (if item 3 changes the fact block, make sure only the writer prompt changes — test).

Write `fix-wave-y4-report.md` early and keep it updated. Return only: status, one-line test summary, concerns.
