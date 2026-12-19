# Spec update, EN only — closing: FA 1.4 (waves X9, X10, X10b, round 13) and GA 1.4 (wave Y14)

Files to edit (EN only; do not touch VI files or the main spec):
- FA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md
- GA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-generation-algorithms.en.md

Both stay version 1.4 (not yet released); extend each change note. Read D:/Project/AIProject/template-specification/CLAUDE.md first (conventions). Never renumber IDs; append. RFC 2119. **(author's call)** for author's calls; **(unverified)** for anything no live run or audit confirmed. Plain English, short sentences. Describe the test repository only as "a web application". No names of people, no email.

## Owner delegation
The owner delegated the open decisions ("do the best solution, except commit"). Record the rulings below as decisions taken under that delegation, still marked **(author's call)** so the owner can overrule them.

## Sources (read; do not invent)
In D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/: `progress.md` from "Owner delegation" to the end (rulings); fix-wave-x9, x10, x10b, y14 briefs and reports.
In D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/: accuracy-audit-slice-round13.md (functional, scoped), accuracy-audit-developer-slice13.md (developer, closing).

## FA changes
1. Q-FA-14: now resolved. FA-RUL-17's not-found wording applies only to entity lookups (get/one/first/scalar_one(_or_none), `select(Model)`, a primary-key `id` column); a column select such as `select(Task.goal_id)` gets the code-built condition. Update FA-RUL-17 and the Q-FA-14 row (status: resolved in X9, confirmed in round 13: BR-GOA-66 V->C).
2. Q-FA-15: resolved by a narrow exception, X4 M5 stays: a non-remapped guard keeps `Rejected with "<message>"`, and when its condition is an error-code comparison (`sqlstate`, `pgcode`, `errno`, `code` vs a literal) the condition is appended as a code span. Confirmed live on slice23 (BR-GEN-50 shows `getattr(cause, "sqlstate", None) == "55P03"`). Add a new FA-RUL id for it and update the Q row.
3. X10 rules as new FA-RUL ids (or changes to existing ones, whichever is right): "given/supplied" rejection per operand, operand matched by name and by stem without `_id` (X10, X10b); a part-by-part condition replaces the recorded one only when it has at least as many comparisons (BR-GEN-65); code spans are built from raw text and are not HTML-escaped inside (only `|` and backtick fencing), text outside spans stays escaped (security); validation rules with the same key but different messages are different rules, each citing its own fact (BR-GEN-68/70, X10 + X10b).
4. ACs: append from the next free AC number after GA's last (GA ends at AC-166 now unless you find higher; the two companions share one namespace) — one per new/changed rule, each with a must-not-fire case.
5. Appendix A.4: add a row for round 13 (scoped, slice22: est. C 76.9 / W 0 / V 23.1 all elements; old types 74.2 / 0 / 25.8; method: scoped re-score of changed rows) and a short point on slice23 (live check by grep of the target rows after X10/X10b; no full audit). Note the one W outside the sample in round 13 (BR-GEN-70) and that X10/X10b fixed its cause. State the functional track is closed.
6. Change note: name X9, X10, X10b, round 13, the new ids and AC range.

## GA changes
1. Wave Y14 in §10: guard check — the "returns None" claim is kept when the function is annotated to return None/Optional and its exit is `return None`; verb check — a code span is the subject only of its own clause (", and the …" clause not judged against it); dangling chain also after clause-level meta removals, openers "Their", "Those", "This section", "Those sections"; Sources lines — a line under a table never moves, and no line moves into a paragraph that keeps its own line (other down-moves allowed; state this exactly, as built). Add ACs after FA's new ones (or before — keep one ordered namespace; say which numbers you used).
2. A.4 point 10 already says the developer track is closed after Y14; update it with Y14's replay result (removals 97 -> 95, both false removals kept, the 3 dangling sites removed, sources-merge 41 -> 36) and Y14's limits (exemption only for annotated functions; a whole-file citation `1-N` orphaned by a removed tail is dropped).
3. Change note: name Y14 and the AC range.

## Report
Write `spec-update-closing-report.md` in this folder: ids added per file, AC range, unverified marks added/removed. Reply only with status and the AC range per file.

## Addendum (controller, after the brief was written)
Waves Z1 and Z2 followed X10b. Read fix-wave-z1-report.md and fix-wave-z2-report.md and the progress.md sections "Wave X10b", "Wave Z1", "Wave Z2". Facts to record:
- FA: rules with the same fact key but a different condition or message (validation and guard facts) get distinct fact ids (a duplicate index in the id, never in the key shown on pages); every other fact kind keeps merging by key (an entity declared in a web type and in a backend model stays one entity). Rule citations and Traceability resolve by fact id. The "given/supplied" check reads operands from the rule's source condition, matches by name and by stem, and ignores stems of 1-2 letters. Live confirmation on slice26 (functional): BR-GEN-68 and BR-GEN-70 cite their own files; BR-GOA-46 uses the code-built statement; 71 pages, no regression in counters. X10b alone (slice24) split the Task entity into two lifecycles and showed `#n` in Traceability; Z1 reverted that (slice25).
- GA: the rollup prompt and the repository summary also use the real component directory (wave Z1); developer slices 14-16 show `apps/web/modules` 0 times after Z1 (slice14 had it 6 times on the overview, from the rollup). Slices 14-16 are checked by grep and citation checks only, not audited: citations 918 / 867 / 883, file and range 100 %.
