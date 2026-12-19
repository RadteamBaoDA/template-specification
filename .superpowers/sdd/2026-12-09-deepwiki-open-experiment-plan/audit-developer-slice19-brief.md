# Brief: targeted accuracy audit, developer pages slice19 (live run after wave Z5, vs slice18)

Read only. Never read `deepwiki-open/.env`. Change no page, repo or code. One output file:
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice19.md`. Write it as you go (a cut-off must leave a usable partial file). Describe the test repository only as "a web application".

## Inputs
- Evidence dir: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/`
  - new run: `slice19-design_pages/`, `slice19-design_run_report.json` (`pre_check_pages`, `removed_units`, `truncated_tails`, `issues`), `slice19-design_citations.json`.
  - baseline: `accuracy-audit-developer-slice18.md` (method, C/W/V rules, W list, false removals #41 #62, broken-text classes, must-fix 1-7) and `slice18-design_pages/`.
- Source of truth: clone `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` at `31d120c`.
- Waves since slice18 (read items and concerns first, same folder as this brief): `fix-wave-z5-report.md`, and X12-4 in `fix-wave-x12-report.md` (same-pronoun chain exemption).

## Method
Targeted, not a full re-score: score every statement on every page with the slice18 C/W/V rules, but reuse slice18 evidence wherever a claim reappears; spend source reading on new or changed claims. Totals must still cover all statements so they compare with slice18.

## Tasks
1. Totals vs slice18 (n 961, C 87.3 / W 1.04 % (10) / V 11.7), page by page.
2. Removed units (96): classify each (W right / C false / V). False-removal count; true facts lost. Name any recurrence of #41 (chained after a removal) or #62 (strip_meta chain).
3. Z5 live checks: chain referent rule; no empty "()" after a label strip; "each feature has a web module and a backend module" generalisation check; `_SILENT_CLAIM` ("without reporting an error", "no failure signal"); soft-delete "row is removed" claims; Sources realign (any Sources line under the wrong paragraph — Z5 concern 3 predicts overview Main Flows). Did each fire where it should, and rightly? Any wrong fire?
4. Broken-text classes: raw labels, glued names, bare "Sources:", dangling openers, orphan list intro, blank-line runs, Sources misplacement, truncated tails (4 listed below).
5. Remaining W, each with source evidence, classed model paraphrase vs rule-catchable.
6. Verdict for the developer track on this live run. Bar: W under 1 %, false removals <= 2, no broken-text class left. If missed, state the real figures; no new wave follows (residuals become the spec's open points).

Reply only: totals line, false-removal count, verdict, residuals for the spec's open points.

## Run facts (controller)
187 s, 15 pages. Citations: file 100 %, range 100 %, with range 86.3 %, names 92.2 % (5 problems; judge them). removed_units 96: meta 30, sources-merge 18, tidy 16, sources 8, exclusive 5, duplicate 5, label 4, dangling 4, guard 2, identifier 1, file_attribution 1, count 1, caller 1. truncated_tails 4 (overview Sources line cut, component--core-auth, component--modules-tasks table cell, key_flows); issues: tail_cut on overview/core-auth/modules-tasks/key_flows, retried_repetition on modules-goals. Controller grep: 0 `apps/web/modules` without `src`.
