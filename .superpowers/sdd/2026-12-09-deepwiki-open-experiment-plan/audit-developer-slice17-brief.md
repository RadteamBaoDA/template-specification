# Brief: full accuracy audit, developer pages slice17 (final round, vs slice13)

Read only. Never read `deepwiki-open/.env`. Change no page, repo or code. One output file:
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice17.md`. Write it page by page as you go.

## Inputs
- Evidence dir: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/`
  - new run: `slice17-design_pages/`, `slice17-design_run_report.json` (`pre_check_pages`, `removed_units`, `truncated_tails`, `issues`), `slice17-design_citations.json`.
  - baseline: `accuracy-audit-developer-slice13.md` (method, C/W/V rules, residual W list classed model paraphrase vs rule-catchable) and `slice13-design_pages/`.
- Source of truth: clone `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` at `31d120c`.
- Waves since slice13 (read items and concerns first, same folder as this brief): `fix-wave-y14-report.md`, `fix-wave-z1-report.md`, `fix-wave-z3-report.md`.

## Method
Same as the slice13 audit. Full re-score: every page, every statement. Reuse slice13 evidence where the same claim reappears.

## Tasks
1. Page-by-page scores and Totals vs slice13 (n 984, C 89.8 / W 0.91 / V 9.2), slice12 (965, 90.2 / 1.3 / 8.5), slice10 (958, 90.6 / 0.8 / 8.6).
2. Slice13 residual W items (A, C, D, E2, I, J, wrong-file cite google.py:11-25): fixed / still / removed (rightly or not) / vague.
3. Removed units: classify each (W right / C false / V). False-removal count; true facts lost. Name any recurrence of earlier false-removal shapes.
4. Live checks of the waves:
   - Y14: return-None exemption, verb clause scope, dangling text after removal ("Their/Those/This section"), Sources line under a table not moved.
   - Z1: `apps/web/modules` (without `src`) anywhere — overview, architecture, rollup summaries, diagrams, index labels.
   - Z3: silent-guard claims, counts taken from a generated table, export-list claims, wrong-file cite re-point; did each fire, and rightly? Did the scope hint (partial-run prompt line) reduce generalisations such as "each module owns agent tools"?
   - Broken-text classes from earlier audits (raw labels, glued names, bare "Sources:", dangling openers).
5. Remaining W, each with source evidence, classed model paraphrase vs rule-catchable (one line on whether a code rule could catch it without false removals).
6. Verdict for the developer track. Bar: W under 1 %, false removals no worse than slice13 (2/97), no broken-text class left.

Reply only: totals line, false-removal count, verdict, must-fix items (if any). The file holds the rest.

## Run facts (controller)
194 s, 15 pages, largest prompt 7,960 tokens (write.section). Citations 891: file 100 %, range 100 %, with range 86.4 %, names 98.8 % (1 problem: account-deletion.tsx:102-102 cited for AccountDeletionDialog/max_length; judge it). removed_units 75 (sources-merge 32, meta 15, duplicate 11, identifier 3, label 3, sources 3, citation 2, dangling 2, caller 1, guard 1, count 1, stored 1). truncated_tails 3; issues: overview retried_unusable + retried_repetition + tail_cut x2, key_flows tail_cut. Controller grep: 0 `apps/web/modules` (without `src`) in page text, 0 `[Heading]()` cites. Page ids keep the slug `component--apps-web-modules-*` (id only, not shown text).
This is the closing audit of the developer track.
