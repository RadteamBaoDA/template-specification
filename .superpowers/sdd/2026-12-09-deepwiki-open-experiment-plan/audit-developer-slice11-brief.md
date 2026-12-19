# Brief: accuracy recheck, developer pages slice11 (scoped, vs slice10)

Read only. Do not read `deepwiki-open/.env`. Do not change any page, repo or code. One output file:
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice11.md`. Write it page by page as you go (do not hold it all to the end).

## Inputs
- Evidence dir: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/`
  - new run: `slice11-design_pages/`, `slice11-design_run_report.json` (has `pre_check_pages`, `removed_units`, `truncated_tails`, `rewritten_units`), `slice11-design_citations.json`.
  - baseline: `accuracy-audit-developer-slice10.md` (method, units, C/W/V rules, its W list, its 7 false removals #4 #5 #6 #17 #38 #60 #81, its broken-text list) and `slice10-design_pages/`.
- Source of truth: clone `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` (use the same commit as the slice10 audit, `31d120c`).
- What changed since slice10 (wave Y11, engine v2 checks only): `D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/fix-wave-y11-report.md`. Read its item list and concerns first.

## Method
Same as the slice10 audit: unit = sentence, table row or Mermaid edge; C / W / V as defined there; counts by hand, ±5 %. The model text is new each run, so score every page; reuse slice10 evidence where the same claim reappears.

## Tasks
1. Page-by-page scores (C / W / V, with W table: line, statement, source evidence) and Totals vs slice10 (C 90.6 / W 0.8 / V 8.6, n 958).
2. Slice10 W items: fixed / still / removed (rightly or not) / vague.
3. Removed units: list every unit in `removed_units` by check. For each, say whether the removed text was W (right removal), C (false removal) or V. State the false-removal count and the true facts lost. Say whether each of the 7 slice10 false-removal shapes recurs.
4. Y11 live checks (the report could not prove these offline):
   - 4a whole-file losses: did any cited file lose all its cites?
   - 4c raw labels `[C1]`, `[E2]`, `[C3]()` and glued capability names: any left?
   - 4e a merged Sources line placed after a later paragraph: any?
   - 4b a bare "Sources:" label followed by an unlinked list item: any?
   - dangling openers after removals ("the same file", "also", "these").
   - Citation names: `slice11-design_citations.json` shows names_supported 68/83 (slice10 30/30) with 15 `problems` ("no named identifier in cited lines", e.g. `modules/goals/public.py:400-401` cited for `reconcile_task_milestone`). For each of the 15, say whether the cited lines support the sentence (narrow cite inside the right function = fine, checker heuristic) or point to the wrong code (real defect). Say whether any Y11 change (citation label fixes) could have caused it.
   - Run facts: 169 s, 15 pages, largest prompt 7,942 tokens (write.section), 799 citations, file and range 100 %, removed_units 88 (sources-merge 37, meta 29, label 5, identifier 5, duplicate 4, sources 4, dangling 1, verb 1, count 1, tidy 1), truncated_tails 5, issues: tail_cut overview ×2, modules-goals, key_flows ×2; no_citation_section architecture Purpose and Scope, configuration Build and Deployment.
5. Remaining W grouped by cause (model wording vs a check that should have caught it), with one line per cause on whether a code rule could catch it without false removals.
6. Verdict: is the developer track good enough to close (W under 1 %, false removals no worse than slice10's 7/81, no broken text class left)? Name any must-fix item; keep the list short.

Report back to the controller only: totals line, false-removal count, verdict, must-fix items (if any). The file holds the rest.
