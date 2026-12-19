# Fix wave Y3 — developer wiki v2: false removals seen in the real run slice5-design

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-y2-report.md`. Evidence: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice5-design_run_report.json` key `removed_units` (42 entries: page, check, text) and the pages in `…/umwelt-os/slice5-design_pages/`. Analysed repository: `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS`.

Scope: only `page_checks.py`, `validate.py`, `writer.py`, `engine_v2.py` under `deepwiki-open/api/services/wiki/understanding/` and tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y3.py`. Another worker edits `fn_*.py`, `reach.py`, `catches.py`, `graph.py`, `parsers.py`, `ui_errors.py` now: do not touch. Not `content.py`, `structure.py`, `prompts.py`. No git commit/stash/checkout/reset. Never read `.env`. No subagents. General rules only.

## Findings to fix (each with a test that you SEE fail before the change)
1. Path-like code spans. Removed: "- `apps/web/` holds the web frontend. Its `src/modules/` folder contains … `fetchTasks` and `getGoal` …" — every name is real; `src/modules/` exists as `apps/web/src/modules/`. Rule: a code span that contains `/` is accepted when, after stripping a trailing `/`, it is a whole-segment sub-path of any repository file path (contiguous segments, anywhere in the path).
2. Clause-level meta removal. Removed whole sentences that carry a fact:
   - "The title is required at the UI layer only; the context does not show a server-side check."
   - "The `multi_workspace_enabled` flag is referenced in `modules/goals/tools.py`, but its value and default are not in the context."
   - "**Configuration.** Key settings include `CSRF_MAX_AGE_SECONDS` (600), `SESSION_COOKIE` (`bbd_session`), login failure limits (…"
   Rule: split the sentence into clauses at `;`, `, but `, `, so `, ` but ` (never inside a code span or parentheses). Remove only the clauses that match a meta pattern. If a clause is left, keep it (capitalise its first letter, end with a full stop, keep its citation). A sentence is removed whole only when every clause is meta. A bold lead-in label (`**Label.**`) is not a clause and stays with the kept text. Find out which pattern removed the "Key settings" sentence and why the code-span guard did not hold; state it in the report.
3. Fragments in the log. Two `meta` units are cut mid-word: "Before reconciliation, the goals are locked by reading them with `session.scal" and "**UI actions.** The account delet". Find the cause (sentence splitting inside a code span? a slice by character offsets? log truncation?) by building inputs that reproduce both, and fix it so that (a) a unit never starts or ends inside a code span, a word, parentheses or a table cell, and (b) what the log shows is exactly what was removed. If the page text left behind is damaged in these two cases (check the two pages), fix that too.
4. Raw text for audits: store every page's text as it was BEFORE the removing checks in the run report under `pre_check_pages` (page key -> text), so a reviewer can diff. Only for engine v2.
5. Table rows removed for a dotted config key (`| \`goals.enabled\` | \`True\` | \`modules/goals/descriptor.py\` |`, `tasks.version`, `goals.erasure_order`, `goals.accepted_proposals`): open `modules/goals/descriptor.py` and `modules/tasks/descriptor.py` in the analysed repository and decide by the code: if the key is real under the cited file in the form `<module name>.<field>` where `<field>` is an identifier assigned/declared in the cited file and `<module name>` is that file's package name, the rule of Y2 item 2 must accept it (extend "known attribute of something named a" with "identifier defined in the file cited in the same row/sentence"); if the field does not exist there, the removal is right. Report which.

## Done when
- From the clone root `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (failures in `fn_*`/`reach`/`catches` tests from the other worker: report, do not fix).
- `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` empty.
- Report table: each of the 42 logged removals of slice5 classified RIGHT / WRONG-now-fixed / WRONG-not-fixed with one line of evidence (grep the repository for identifiers).

Write `fix-wave-y3-report.md` early and keep it updated. Return only: status, one-line test summary, concerns.
