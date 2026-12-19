# Spec update, EN only — final round: FA (wave X11, round 14) and GA (wave Z3, slice17 audit)

Files to edit (EN only; do not touch VI files or the main spec):
- FA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md
- GA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md

Both stay version 1.4 (not yet released); extend each change note with a "final round" entry. Read D:/Project/AIProject/template-specification/CLAUDE.md first (conventions). Never renumber IDs; append. RFC 2119. **(author's call)** for author's calls (the owner delegated decisions: "do the best solution, except commit"); **(unverified)** for anything no live run or audit confirmed. Plain English, short sentences. Describe the test repository only as "a web application". No names of people, no email. Keep LF/CRLF as the file has it.

ACs: FA and GA share one namespace; the last used is AC-177. Append from AC-178: FA's new ACs first, then GA's. Each new rule gets one AC with a must-not-fire case.

## Sources (read; do not invent)
In this folder: `progress.md` from "## Final round" to the end; fix-wave-z3-brief/report.md, fix-wave-x11-brief/report.md.
In D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/: accuracy-audit-slice-round14.md (functional, slice27), accuracy-audit-developer-slice17.md (developer, slice17).

## FA changes
1. Wave X11 rules, as new ids in the right sections (or changes to existing ids, whichever is right):
   - qualifier kept: a model sentence is refused when an operand's distinguishing last segment (`hash` in `token_hash`) has no word in it while the stem does; generic tails (`id`, `value`, `data`, `at`) never fire; prefix match of 5 letters (limit: `expires_at` is not covered). Live: BR-AUT-13 and BR-AUT-10 keep their qualifiers (round 14).
   - try/except-raises guard form: a try body of one statement with a call, whose except raises a different exception, gives the condition "`<call> raises <E1> or <E2>`" as a code span; a bare re-raise stays unrecognised. Live: BR-GOA-91; "If the condition is not met" appears 0 times (round 14).
   - use-case condition-check step that falls back to the template names the rule id and its statement ("does not break this rule: BR-xxx: Rejected with ... when ..."). Live: 46 steps, C 36 / W 0 / V 10 (the 10 name only a message: vague, not false).
2. Q-FA-11: was "no sound rule"; now partly resolved by the qualifier rule (attribute-chain qualifiers only). Update the row and the A.4 table row. BR-GOA-91: resolved (update A.4 point 10 and 14 text).
3. FA-RUL-23 (fuller condition): round 14 found BR-GEN-65 again shows 4 of 8 checks (slice26 showed the fuller one). Mark the rule's live effect as not stable and add a new open point Q-FA-16 for it (cause unknown; **(unverified)** until traced).
4. Q-FA-10 (template goals): round 14 found every sampled use-case goal is the template sentence (worse than round 10's 9). Update the row with that fact; status stays "no sound rule".
5. Appendix A.4: add a round 14 row (full audit, slice27, 18-page sample: all elements 1,053 C 78.5 / W 0.1 / V 21.4; old types 760: 76.6 / 0 / 23.4; without tests 927: 82.5 / 0.1 / 17.4) and a point listing: 25 V->C and 6 C->V moves; the two new W (NW3 "AI-proposed plans" on the goal/task feature page, overview and a use-case title; NW4 UC-ACC-04 step 2, outside the sample), both model wording; borderline BR-GOA-79 / UC-GOA-06 E11 scored V. The functional track stays closed (W only model wording; V lower than round 12).
6. Change note entry naming X11, round 14, new ids, Q-FA-16, AC range.

## GA changes
FA was done first and used AC-178..AC-180. GA's new ACs start at AC-181. Edit only the GA file in this dispatch.
Sources added: fix-wave-z4-brief/report.md (this folder); progress.md entries "Z3", "Developer audit slice17", "Z4".
1. Wave Z3 checks in §10 (new check numbers after the last one, or extend the right existing check): wrong-file citation re-pointed to the one defining file (narrow: one sentence, one defined name, cited file neither defines nor mentions it); silent-guard claim judged by the guarded block's code (any call before `return` refutes it); count claim whose N equals a generated table's row count, kept only when facts give N; export-list claim against the entry file's export list (removes the whole sentence: coverage cost); scope hint for partial runs (prompt fact line per partly indexed parent folder; no removal, D-41).
2. Wave Z4 checks in §10: caller check keeps the sentence when the first span names a function defined more than once; identifier check skips expression spans (`\w(`, `...`, `…`); file-attribution list ("`<file>` defines/contains X, Y") removed when a named symbol is defined in another snapshot file and not in `<file>`; paragraph-level "returns None" claim refuted by a raising helper whose verb shares a stem with the clause (heuristic, mark **(author's call)**); dangling openers "Within/Of/Among those/these" and in-sentence "this <noun>" after any removal kind; blank-line runs collapsed (never in code fences); internal label "Not named in source" rendered `—`.
3. Appendix A.4: rows for slice14-16 (grep and citation checks only: citations 918 / 867 / 883, file and range 100 %; `apps/web/modules` 0 from slice15) if not already there; a row for slice17 full audit (968 units: C 88.3 / W 1.03 / V 10.6; false removals 3 of 75; citations 891, file and range 100 %, names 98.8 %; largest prompt 7,960 tokens); a row "slice17 after Z4, replay estimate" (W 5 sites, about 0.5 %; false removals 1 of 79: a true sentence dragged by the dangling chain after a right removal; slice13 replay 0 new fires). Say plainly this is a replay of the checks on the live run's pre-check pages, not a new live run.
4. Update the closing point (A.4 point 10 or the last point): the developer track closes on the Z4 replay estimate; residual W are model paraphrase (name them from the slice17 audit's Task 5 list, those not removed by Z4); the scope hint's effect is not measured apart from the run (**(unverified)**). Remove any `(unverified)` mark on Y14/Z1 items that the slice17 audit confirmed (Z1: 0 `apps/web/modules`; Y14 checks seen in the audit).
5. Change note entry: final round, Z3, Z4, slice17 audit, AC range.

## Report
Write `spec-update-final-report.md` in this folder: ids added per file, AC range, unverified marks added/removed. Reply only with status and the AC range per file. (Report: append a GA part if the file exists.)
