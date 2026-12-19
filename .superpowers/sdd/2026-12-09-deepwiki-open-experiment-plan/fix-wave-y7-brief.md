# Fix wave Y7 — developer wiki v2: open points of Y6 and fact hints for the writer

Read first: `implementer-rules.md`, `fix-wave-q-common.md`, `fix-wave-y6-report.md` (concerns), and `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice4.md` (remaining W list). Analysed repository: `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS`.

Scope: only `writer.py`, `engine_v2.py`, `page_checks.py`, `validate.py`, `context.py`, `brief.py` in `deepwiki-open/api/services/wiki/understanding/`; tests in `deepwiki-open/tests/backend/understanding/test_und_fixwave_y7.py`. Another worker edits `fn_*.py`, `reach.py`, `catches.py`, `graph.py`, `parsers.py`, `ui_errors.py`, `origins.py` now: do not touch them. Not `content.py`, `structure.py`, `prompts.py`, `llm.py`. Extraction cache keys must not change (pinned hash test). No git commit/stash/checkout/reset. Never read `.env`. No subagents. General rules only. Each item: test first, see it fail.

## IN
1. Generic last segment: Y6 rule 1 accepts the last segment only when it is distinctive: length >= 4, not an English stop word or a common verb/preposition (keep a small list in code: out, in, on, up, set, get, run, add, new, all, any, ...) and it occurs in the cited lines as an identifier (not inside a string literal or comment). Else go to the next rule (`shell.sign.out` must not become `out`).
2. Invented dotted label keys: "every segment occurs in the cited file" is replaced by: the key occurs as written in the file (code or string literal), OR as a contiguous chain in code (`a.b.c` attribute chain or `a["b"]["c"]`), OR as a translation key in a catalogue file (dotted path of nested keys). Scattered words do not count. (`validation.title.required` etc.: check each against the repository and report which are real.)
3. UI action rewrite (Y6 rule 2) uses `label_key` when `label` is absent: resolve it through the label catalogue the understanding model already has (FA-LBL-06 lookup); unresolved -> humanised last segment of the key.
4. Rule 6 verb test as written in the Y6 brief.
5. Writer hints from facts (block shown to the writer; no output check):
   a. A function or class whose only callers in the call graph are test files is marked "used only by tests" (arch:173 `GoalService` as write path).
   b. A write fact whose line is inside an `if`/guard gives its condition in words ("only when <humanised condition>", from the enclosing `if` test text, cut at 80 chars) (core-auth:161 `last_seen_at`).
   c. A UI control with a `disabled={expr}` gives "disabled when <expr>" literally (arch:201 isAdminViewer reversed).
   d. Events declared but never emitted: already Y6/Y5 — check it is still in the block, test.
6. Call-pair check from Y2: re-run on the three remaining wrong-caller W of the audit (tasks:56 `export_page` validates fences, tasks:57 `create_task_in_uow` reconciles, tasks:128 `list_tasks` uses `_task_goal_locator`) using `pre_check_pages`-style input built from the audit's quoted sentences and the real function bodies; if the check misses them, find why (verb list? two-level body search too wide?) and fix within the brief of Y2 item 3 without raising false removals on the slice6 `pre_check_pages` (replay: list removals before/after).

## Done when
- Clone root: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` passes (baseline 746; other worker's transient failures: report, do not fix); v1 diff empty.
- Replay on `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice6-design_run_report.json` `pre_check_pages`: rewrites and removals before/after, each with its sentence.

Write `fix-wave-y7-report.md` EARLY and keep it updated. Return only: status, one-line test summary, concerns.
