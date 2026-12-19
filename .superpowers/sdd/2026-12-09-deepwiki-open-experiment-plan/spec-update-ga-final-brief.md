# Spec update, EN only — GA 1.4 final (developer waves Y10 to Y13, slices 10 to 12)

File to edit (EN only; do not touch any VI file, FA, or the main spec):
D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md (GA, version 1.4, not yet approved — keep version 1.4, extend its change note).

Read D:/Project/AIProject/template-specification/CLAUDE.md first (spec conventions). Follow the existing document exactly: never renumber IDs, append; RFC 2119; **(author's call)** for author's calls; **(unverified)** for anything no audit confirmed; plain English, short sentences, one term per idea. Describe the test repository only as "a web application" (never its name or URL). No email, no names of people.

## Sources (read; do not invent results)
In this folder (D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/):
- `progress.md` sections from "Wave Y10" onward (Rulings carry decisions and costs).
- fix-wave-y10, y10b, y11, y12, y13 briefs and reports.
In D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/:
- accuracy-audit-developer-slice10.md, slice11.md, slice12.md (results, false removals, W causes).
- run reports `slice10-design_run_report.json`, `slice11-…`, `slice12-…` only if you need a number the audits lack.

## What to change
1. §10 checks 4–21: update each check's text to the rule as now built (Y10–Y13 changes: D-41 whole-run flag — "no reference" rules fire only when the run has no included dirs and no included files; identifier check skips dotted Component.prop names, globs, regex spans in table cells, names from unindexed packages on partial runs; call_pair needs both functions defined in the snapshot plus the claim-shape rules of Y11; dangling chain on every removal path with the page-subject exemption; Sources lines never move to an earlier or later paragraph; raw labels and section-anchor cites `[Heading]()` are dropped and a section left with no cite goes to repair; repair cites in `[path](path)` form kept; trigger precision (own condition, purpose clause, per-request dependency); verb check uses the grammatical subject, inline comparisons count as checks, compound subjects judged per name; guard and stored wording widened; diagram containment edges are not dependencies). Remove **(unverified)** marks only where an audit of slices 10–12 confirms the rule fired rightly or held; keep or add them otherwise, saying why.
2. Add new numbered checks after 21 only for rules that are genuinely new (not a change to an existing check). Add the component display path rule (component id and page slug unchanged; text, diagrams, titles and index labels show the real directory, e.g. with `src`) where it belongs (§9 code-generated parts or §6.3 post-processing).
3. §13: append acceptance tests from AC-154 on (FA uses up to AC-153; shared namespace), one per new or changed rule, each with a must-not-fire case taken from the audits' false removals.
4. D-41 text in §10: keep "proposed; author's call", add the whole-run flag and Y11 D-3 (on partial runs, names from unindexed import packages are kept).
5. Appendix A.4: add rows slice 10, 11, 12 (pages, statements, C, W, V, false removals, largest prompt) and a row "slice 13" with every cell "pending" — the controller fills it. Update "How to read it" with the measured trend (W 0.8 → 1.7 → 1.3, false removals 7/81 → 3/88 → 7/83 and their causes), the finding that most remaining W is model paraphrase that varies run to run, and the causes table (rule vs no sound rule). State plainly that the < 1 % W bar was met once (slice 10) and not held.
6. Version cell: extend Change note 1.4 to name waves Y10–Y13, slices 10–13, checks changed, AC range added. Keep it one paragraph.

## Report
Write `spec-update-ga-final-report.md` in this folder: sections touched, IDs added, unverified marks removed/kept with reason. Reply only with status and the AC range added.
