# Fix wave Y6 — developer wiki v2: better rewrites of fact keys (small)

Read first: `implementer-rules.md`, `fix-wave-y5-report.md` (concerns 1 and 3). Scope: only `page_checks.py`, `validate.py`, `writer.py`, `engine_v2.py` in `deepwiki-open/api/services/wiki/understanding/`; tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y6.py`. Nothing else. No git commit/stash/checkout/reset. Never read `.env`. No subagents. See each test fail first. General rules only.

Change the rewrite of a fact-key code span (wave Y5 item 2), first match wins:
1. The key's last segment (split on `.` and `:`) is a token that occurs in the fact's cited lines -> the span becomes that segment in a code span (`goals.enabled` -> `enabled`; `AcceptPlanButton.onClick` stays when `onClick` and `AcceptPlanButton` both occur in the cited file -> then keep the span as it is: a key whose every segment occurs in the cited FILE is treated as real and is not rewritten).
2. A UI action fact with a label text -> `the "<label>" action in \`<component or file name>\`` (label escaped; never a bare function name that is not the handler).
3. Guard/rule fact with a known function -> "a check in `<fn>`".
4. Other fact with a known function -> "`<fn>`" ONLY when the sentence's verb is not a call verb with the span as its object ("runs", "calls", "invokes", "triggers", "through", "via" directly before the span); with such a verb the span is replaced by "the handler in `<fn>`".
5. Table cell that is only the span -> rules 1-2, else "—". A cell with other text keeps the text and applies rules 1-4 to the span.
6. Nothing applies -> the span and an enclosing pair of parentheses are dropped if the sentence still has a subject and a verb around it (span was not the grammatical subject at sentence start and not the object right after a verb); else the unit is removed as before.

Replay on `pre_check_pages` of `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice6-design_run_report.json` and list all rewrites (from -> to, with the sentence) in the report so the controller can read them.

Done when the suite passes from the clone root: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` (baseline 740) and `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` is empty.
Write `fix-wave-y6-report.md`. Return only: status, one-line test summary, concerns.
