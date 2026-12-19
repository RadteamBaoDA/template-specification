# Fix wave Z5 (round 15, developer track) — brief

Source: Opus live audit of developer run slice18 (after Z4):
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice18.md` — read "Task 3: removed units" (#40, #41, #62, #12), "Task 6: broken-text classes", "Task 7: remaining W by cause" and "Task 8: verdict / Must-fix" (lines ~232-344) first; they hold the exact sentences, page lines and source evidence. Wave X12 (just landed, uncommitted, in the same tree) changed `page_checks._map_sentences` chaining (same-pronoun exemption) — read `fix-wave-x12-report.md` (same folder as this brief) item 4 so you build on it, not against it.
Clone: `D:/Project/AIProject/template-specification/deepwiki-open`, package `api/services/wiki/understanding/` (page_checks.py, validate.py, writer.py and neighbours). Do not commit.

## Constraints (binding)
- Never read or quote `deepwiki-open/.env`. No `git commit/stash/checkout --/reset`.
- Engine v1 unchanged: `git diff --stat HEAD -- api/services/wiki/content.py api/services/wiki/structure.py api/services/wiki/prompts.py` prints nothing.
- `grep -c "no_html(_replacement" api/services/wiki/understanding/fn_pages.py` stays 1.
- Do not touch `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`. Do not edit functional-track files changed by X12 (`actors.py`, `brief_naming.py`, `fn_pages.py`, `fn_phrase.py`, `engine_functional.py`) unless a developer item strictly needs it.
- New tests in `tests/backend/understanding/test_und_fixwave_z5.py`. Suite (clone root) green, baseline 1299:
  `.venv/Scripts/python -m pytest tests/backend/understanding tests/backend/services tests/backend/routers tests/backend/schemas -q -p no:cacheprovider`
- Every new removal rule needs at least one must-fire and one must-not-fire test taken from the audit's real sentences. Prefer keeping text over removing it when unsure (a false removal is worse than a V). Mark changes `# Z5-n`.

## Items (the audit's must-fix list)
1. Chained removals #41 (core-auth: "It also returns `None` when the subject or identity ownership check fails." chained after the right `none_claim` removal #40) and #62 (configuration: four `Settings` values sentence removed by the chain in `strip_meta` although its "These" refers to a kept sentence). Find why X12's exemption did not keep #41 (X12 replay on slice18 showed 0 diff) and fix; in `strip_meta`, do not chain when a kept earlier sentence in the same paragraph carries the referent. Must-not-fire: #41, #62. Must-fire: slice17 overview `:30` chain (see `accuracy-audit-developer-slice17.md` / Z4 report).
2. Label strip (#12): when a stripped label is the whole content of a parenthesis, drop the parentheses too (no empty "()"; architecture `:105`).
3. Generalisation claim: "each feature/module has a web UI module … and a backend module" (unhedged) — check against the snapshot's folder listing (a feature counts only if both a web module folder and a backend module folder exist for it) or remove the sentence when not every indexed feature has both. Must fire on web goals `:31`, web tasks `:24`, `index--architecture`; must not fire on overview `:105`.
4. Add "without reporting an error" and "no failure signal" to `_SILENT_CLAIM` (item D, web account `:122`), with the existing silent-guard judgement.
5. Soft delete: a sentence saying a row "is removed/deleted" (or "before the row is removed") for a function whose code only sets `deleted_at` (or another soft-delete column) and does not call a delete — refute it (key_flows `:111`, `delete_task`). Must-not-fire on a real hard delete.
6. Sources realign: when every cite of a Sources line belongs to the next paragraph (cited names/lines appear only there), move the Sources line under that paragraph (overview Main Flows, architecture Endpoints). Reuse the existing realign that fixed key_flows Error Handling.
7. Optional, only if small and safe: drop the one-sentence stub a tail cut leaves (overview `:92`).

## Replay
Re-run page checks on `pre_check_pages` of `experiment-evidence/umwelt-os/slice13-design_run_report.json`, `slice17-design_run_report.json`, `slice18-design_run_report.json` (approach in `fix-wave-z4-report.md` / `fix-wave-x12-report.md`). Report per slice: removals before/after, and each changed removal or kept sentence with item number, and whether each audit site above now behaves as required. slice13 should show no new false removals.

## Report
Full report to `fix-wave-z5-report.md` (same folder as this brief); if the write is refused, put it in your final reply. Return only: status (DONE / DONE_WITH_CONCERNS / BLOCKED), suite count line, gate outputs, replay counts, one line per concern.
