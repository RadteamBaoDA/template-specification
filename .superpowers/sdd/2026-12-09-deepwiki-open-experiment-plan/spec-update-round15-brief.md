# Spec update, EN only — round 15: FA (wave X12, functional audit round 15)

File to edit (EN only; do not touch VI files, GA or the main spec):
- FA: D:/Project/AIProject/template-specification/specification/code-wiki/2026-12-09-code-wiki-functional-algorithms.en.md

Read D:/Project/AIProject/template-specification/CLAUDE.md first (conventions). Version 1.4 was committed; bump the header to **1.5** (still "aligned with SPEC-CWIKI-001 v1.6") and put a new "Change note 1.5, round 15 (...)" entry FIRST in the Version cell, before the 1.4 entries. Never renumber IDs; append. RFC 2119. **(author's call)** for author's calls (owner delegated decisions); **(unverified)** for anything no live run or audit confirmed. Plain English, short sentences. Describe the test repository only as "a web application". No names of people, no email. The file is CRLF: keep CRLF (if your tool writes LF, convert the whole file back to CRLF before finishing).

ACs: FA and GA share one namespace; the last used is AC-192. FA's new ACs start at **AC-193**. Each new rule gets one AC with a must-not-fire case.

## Sources (read; do not invent)
In this folder: `progress.md` from "## Round 15" (or "analysis round 15") to the end; `analysis-round15-brief.md`; `fix-wave-x12-brief.md`, `fix-wave-x12-report.md`.
In D:/Project/AIProject/template-specification/deepwiki-open/experiment-evidence/umwelt-os/: `accuracy-audit-slice-round15.md` (functional, slice28, the round-15 audit) and `accuracy-audit-slice-round14.md` (for the round 14 statements you correct).

## FA changes
1. Correct the round-14 statements that round 15 traced:
   - FA-RUL-23, Q-FA-16 and Appendix A.4 point(s) that say BR-GEN-65 showed 4 of 8 checks in round 14 / "cause unknown": slice26 showed 4 checks; the 8-check form seen in slice23/25 was model wording. Cause traced: the `rule_missing` path used the fact's recorded 4-part condition instead of the rule's own condition. Fixed in X12-1. Round 15 (slice28): BR-GEN-65 shows all 8 parts on the rules page and lifecycle Owner; BR-AUT-25 and BR-GEN-73 complete. Q-FA-16: status "met in one run; open until a second run confirms" (the auditor's advice).
   - Q-FA-10: it is mostly a code fallback, not model output. The generic actor was refused because the actor slot was printed in the prompt (19 of 25 refusals in slice27); runs since slice16 had 22-26 fallbacks of 32 with no trend ("worse" came from a 9-case sample). X12-2 (neutral actor, goal fallback, `goal_refused` in the run report) brought slice28 to 9 fallbacks of 32 (generic_actor 2, slot_check 5, conditional_effect_entity 2); all 9 fallback goals true. Remaining gaps: `neutral_actor` leaves "with account write access" (UC-AUT-08, UC-AUT-05 still fall back) and garbled one kept model goal (UC-GOA-06 "A workspace the user updates …"). Status: partly resolved.
   - NW3 ("AI-proposed" plans): source was the brief's domain line taken from the README; X12-3 check on AI claims (verify_sentence, llm part, use-case title). Round 15: 0 "AI-proposed"/"proposed by AI"/"AI-assisted" (round 14: 6/2/1).
   - NW4: model wording; no sound check. Round 15 reads it as true but vague (V); may return.
2. New rules for wave X12 as new ids in the right sections (read the X12 report for exact behaviour; one AC each from AC-193): rule-missing row takes the rule's own condition + coverage guard on `_not_found` (X12-1); neutral actor and goal fallback without generic actor or placeholders, `goal_refused` recorded (X12-2); unsupported AI claim refused (X12-3). X12-4 is developer-track (GA); skip it here.
3. New open points / rule candidates from the round-15 audit (append Q-FA-17 onward, or extend existing rows, whichever is right; mark proposals **(author's call)** and unverified where not built):
   - NW5 (one W in the sample): BR-GOA-80 merges three raise sites; its wording "under a row lock" is true only for the two locked ones, and the view-task row E3 cites `get_task` (`tasks/public.py:668-681`), which takes no lock. Cause: rule merge, not the model. Candidate: a row takes its own raise site's condition when a merged rule spans sites with different locks, or split the rule by site (FA-RUL-19/25). Not built.
   - FA-RUL-18 candidate: refuse an empty condition (BR-GEN-45 is now the message alone, on the rules page and 6 exception rows) and a condition that only repeats the quoted message (BR-AUT-08); fall back to the raise-site code. Not built.
   - Q-FA-11: BR-AUT-10 and BR-GEN-37 lost "active"; the qualifier sits in a called function's name (`get_active_account`), outside FA-RUL-26. Candidate extension. Not built.
   - FA-RUL-17/22: the "given" check covers rule statements only, not use-case exception rows (UC-GOA-05 E1 "If no goal is given").
   - Two dangling sentences after a removal ("both" in the goal/task feature page, "The check" in owner setup).
   - NW6: overview prose "Visitors can sign in with a username and password" — login takes an email. Model wording.
4. Appendix A.4: a round 15 row (slice 28, after X12; sample 1,054: C 79.4 / W 0.1 (1) / V 20.5; old types 760: 77.8 / 0.1 / 22.1; without the test page 928: 83.5 / 0.1 / 16.4) and a point: 15 V->C (13 goal sentences), 6 C->V, 1 C->W, 1 W->C; X12 live checks C 9 / W 0 / V 2; NW5 and NW6 as above; FA-RUL-20, 21, 23, 24 hold in live output. Run facts: 186 s, 71 pages, 32 use cases, citations file 100 %, range valid 98.97 %, with range 95.6 %.
5. Closing statement (A.4 point 14 or the last point), honest: accuracy is the best of the series and V is lower than round 14 (216 vs 225), but the track does not strictly meet "W only model wording" in round 15, because NW5 comes from the rule merge. It is recorded as an open point; no further wave was run (the experiment stops at round 15 by the owner's schedule **(author's call)**).
6. Change note 1.5 entry naming X12, round 15, new ids, open points, AC range.

## Report
Write `spec-update-round15-report.md` in this folder: ids added, AC range used, unverified marks added/removed, header version. Reply only with status and the AC range.
