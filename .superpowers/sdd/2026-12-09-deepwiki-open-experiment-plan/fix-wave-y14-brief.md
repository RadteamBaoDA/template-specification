# Fix wave Y14 — developer wiki, closing precision fixes (unit tests + replay only)

Source of truth: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice13.md (false removals #63, #82; dangling tails overview :43 :74, configuration :32; Sources merges architecture #25, key_flows #84, two on modules-goals; must-fix 1-4). Replay on `slice13-design_run_report.json` `pre_check_pages`. Source repo, read-only: C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

The developer track closes after this wave (audit verdict: no further live audit). Precision only. No new W rule.

Read `implementer-rules.md` in this folder first. Files you may change: engine v2 only (page_checks, validate, writer, engine_v2 and their helpers) plus a new `tests/backend/understanding/test_und_fixwave_y14.py`. Functional files and engine v1 (`content.py`, `structure.py`, `prompts.py`) unchanged. Do not change an existing assertion; if one must change, stop and report BLOCKED with the reason.

## Items (each: must-fire and must-not-fire tests from the audit text)
1. Guard check, Y9-3 "returns `None`" pattern: do not fire when the guard's exit really is `return None` (or a bare `return` in a function annotated/used as returning None-able). #82 (`get_active_account` sentence) must be kept.
2. Verb check: a code span is the subject only of its own clause. In "`X` handles …, and the update path reconciles …" the verbs of the later ", and the …" clause are not judged against X. #63 must be kept.
3. Dangling chain after clause-level meta removals too; add openers "Their …", "This section …", "Those sections …" when their referent was in the removed clause/sentence. Must fire on overview :43, :74, configuration :32 (replay). Keep the page-subject exemption.
4. Sources merge: a Sources line whose table or paragraph lost its line is never merged into a later paragraph's line; if it has no own paragraph left, drop it (its cites already appear elsewhere) or keep it in place — never move it down. Sites: architecture #25, key_flows #84, two on modules-goals.

## Report
Write `fix-wave-y14-report.md` here: per item change (file:function), tests, replay (removals before/after, false removals kept, new fires classified). Reply only with status, one-line suite summary (`.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider` from the clone root, baseline 1180), gates, concerns.
