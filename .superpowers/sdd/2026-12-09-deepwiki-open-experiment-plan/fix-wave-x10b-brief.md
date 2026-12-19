# Fix wave X10b — two leftovers of X10 seen on live slice23

Evidence: D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/slice23-functional_pages/fn-rules--cap-gen.md lines 81, 83, 174, 176; fn-rules--cap-3f0d8680.md BR-GOA-46. X10 report: fix-wave-x10-report.md in this folder. Source repo, read-only: C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS.

Same file rules as X10 (functional package files + new `tests/backend/understanding/test_und_fixwave_x10b.py`; engine v1 and engine v2 developer checks unchanged; no_html gate stays 1; no existing assertion changed — else BLOCKED). Read `implementer-rules.md` first.

1. **Citation of split rules.** X10 split BR-GEN-68 (goal export, `modules/goals/public.py:173-174`) and BR-GEN-70 (task export, `modules/tasks/public.py:154-155`) correctly, but BR-GEN-70 still cites `goals/public.py:173-174` in its row and in Traceability, because both facts share the key `export_page.owner_kind_limit` and the citation/trace lookup is by key. Each rule must cite the path and lines of its own fact(s). Test: two custom validation facts with the same key and different messages in two files give two rules, each citing only its own file in the row and in Traceability.
2. **"given" per operand, by stem.** BR-GOA-46 still reads "Rejected when no goal is given and the task is absent …" (`goal_id` comes from `select(Task.goal_id)`, `modules/tasks/public.py:788-802`). X10's operand match misses "goal" for `goal_id`. Match an operand also by its stem without `_id`/`Id`, and "goal ID"/"goal id". Must fire: this sentence -> code-built statement. Must not fire: "given" about a payload operand; a sentence where the "given" noun is a request/route operand.

Report to `fix-wave-x10b-report.md` here. Reply only with status, one-line suite summary (baseline 1209), gates, concerns.
