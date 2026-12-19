# Brief: full accuracy audit, developer pages slice18 (live run after wave Z4, vs slice17)

Read only. Never read `deepwiki-open/.env`. Change no page, repo or code. One output file:
`D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/accuracy-audit-developer-slice18.md`. Write it page by page as you go (a cut-off must leave a usable partial file). Describe the test repository only as "a web application".

## Inputs
- Evidence dir: `D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/`
  - new run: `slice18-design_pages/`, `slice18-design_run_report.json` (`pre_check_pages`, `removed_units`, `truncated_tails`, `issues`), `slice18-design_citations.json`.
  - baseline: `accuracy-audit-developer-slice17.md` (method, C/W/V rules, residual W list, false removals #17 #53 #54, broken-text classes) and `slice17-design_pages/`.
- Source of truth: clone `C:/Users/doana/.adalflow/repo/RadteamBaoDA_Umwelt-OS` at `31d120c`.
- Wave since slice17 (read items and concerns first, same folder as this brief): `fix-wave-z4-report.md`.

## Method
Same as the slice17 audit. Full re-score: every page, every statement. Reuse slice17 evidence where the same claim reappears.

## Tasks
1. Page-by-page scores and Totals vs slice17 (n 968, C 88.3 / W 1.03 / V 10.6), slice13 (984, 89.8 / 0.91 / 9.2).
2. Slice17 residual W items (core-auth :69 file-attribution list, :208, the others in the slice17 file): fixed / still / removed (rightly or not) / vague.
3. Removed units (64): classify each (W right / C false / V). False-removal count; true facts lost. Name any recurrence of #17 (caller, function defined more than once), #53 (identifier on expression span), #54 (chained dangling).
4. Live checks of wave Z4: caller ambiguity keep, expression-span skip, file-attribution list check (item L), raising-helper "returns None" refutation, dangling openers "Within/Of/Among those/these" and in-sentence "this <noun>", blank-line runs collapsed, "Not named in source" -> `—`. Did each fire where it should, and rightly?
5. Scope hint (Z3, partial-run prompt line): count claims about folders/modules not in the indexed dirs (tasks, goals, auth, account, en-us) or generalisations such as "each module owns agent tools", vs slice17.
6. Broken-text classes from earlier audits (raw labels, glued names, bare "Sources:", dangling openers, blank-line runs, truncated tails — 5 tails listed below).
7. Remaining W, each with source evidence, classed model paraphrase vs rule-catchable (one line on whether a code rule could catch it without false removals).
8. Verdict for the developer track on this live run. Bar: W under 1 %, false removals <= 2, no broken-text class left.

Reply only: totals line, false-removal count, verdict, must-fix items (if any). The file holds the rest.

## Run facts (controller)
211 s, 15 pages. Citations 889: file 100 %, range 100 %, with range 86.8 %, names 4/5 (1 problem: apps/web/src/modules/tasks/api.ts:29-29 cited for fetchTasks; judge it). removed_units 64 (meta 25, sources-merge 20, sources 6, duplicate 3, dangling 2, label 2, tidy 2, stored 2, guard 1, identifier 1). truncated_tails 5 (overview x2, architecture, component--modules-goals, key_flows); issues: overview retried_unusable + tail_cut x2 + no_citation_section:Repository Layout. Controller grep: 0 `apps/web/modules` (without `src`) in page text. Page ids keep the slug `component--apps-web-modules-*` (id only).
This audit confirms (or not) the developer-track closing that slice17 + Z4 replay estimated (W ~0.5 %, 1 false removal).
