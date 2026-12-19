# Fix wave Y12 — developer wiki, slice11 must-fix (final developer wave)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice11.md (Task 6 must-fix list, Task 3 removals #35 #62 #72, Task 4 broken text, Task 5 W causes). Replay on `slice11-design_run_report.json` `pre_check_pages`. Source repo, read-only: C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Rules: read `implementer-rules.md` in this folder first; it binds you. Files you may change: engine v2 only (engine_v2, writer, page_checks, validate, brief, context, model, llm, plan code, and `files.py` only if item 1 needs it) plus a new `tests/backend/understanding/test_und_fixwave_y12.py`. Functional files (fn_*, engine_functional and their helpers) stay unchanged in behaviour; engine v1 (`content.py`, `structure.py`, `prompts.py`) must show an empty diff. Never change an existing test assertion without saying why in the report.

Target: on replay, items 2, 3 and 4 fix the sites the audit names, with 0 new false removals. Every rule gets must-fire and must-not-fire tests taken from the audit text.

## Items

1. **Component display path keeps `src`.** `component_of` (`api/services/wiki/understanding/files.py:70-84`) maps `apps/web/src/modules/goals/x.tsx` to `apps/web/modules/goals`. The pages then claim the code lives under `apps/web/modules/…` (4 W sites). Do NOT change the component id: it is the grouping key and the page slug (`component--apps-web-modules-goals`), and the functional track depends on it. Instead, wherever a component's location is shown to the writer prompt, the component diagram and the index link labels, show the real directory: the longest common directory of the component's member files (e.g. `apps/web/src/modules/goals`). Test: a component with files under `apps/web/src/modules/goals/` shows `apps/web/src/modules/goals` in the writer context and the diagram label; the id and slug do not change.
2. **Widen the two Y11 W rules to the wording they missed.**
   - a. `stored` (`_NOT_STORED`): also "rather than / instead of … entered by hand / set by hand / stored". Audit site: goal progress "calculated … rather than entered by hand".
   - b. `guard` (`_SILENT_CLAIM`): also "does not raise an error", "simply stops", "plain return". Audit site: the `!latest` guard. Same firing condition as Y11 (the guarded block makes a call before its `return`).
3. **Sources merge must not move a line upward.** When merging duplicate Sources lines, keep each Sources line right after its own paragraph; drop only duplicate cites from the later line, never move the line into an earlier paragraph. Sites: overview `:88`, architecture `:211`. Keep Y11 item 4e's behaviour (no line placed after a later paragraph).
4. **Precision (optional in the audit, do them; both are cheap):**
   - a. The dangling-opener and pronoun chain does not fire on sentences that open with the page subject ("This component", "This module", "Its" when the page has one subject). False removals #35, #62.
   - b. The identifier check skips regex spans in table cells (a backticked span with regex metacharacters such as `^ $ \d [ ] ( ) + * ?` or `\`). False removal #72 (slice9 #30 shape).
5. **Repair-pass cites.** The audit says citations written in `[path](path)` form by the repair pass were dropped (8 on architecture Purpose and Scope, 1 on configuration). Find which check drops them and keep them when the path resolves to a file in the snapshot (normalise the form to the generator's cite form if the rest of the pipeline needs that).

Out of scope: paraphrase W the audit lists as model wording (auth "private to the auth module", `_google_link_branch` None, `GoalService` routing, `_task_goal_locator`); the citation-name checker heuristic.

## Report
Write `fix-wave-y12-report.md` in this folder: per item, what changed (file:function), tests added, replay result (sites fixed, removals before/after, any new fire classified right/false). Then reply with status, one-line test summary (full suite: `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` from the clone root, baseline 1114), gates result, concerns.
