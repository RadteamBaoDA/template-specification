# Spec update closing report (EN only)

Status: DONE_WITH_CONCERNS

## FA (code-wiki-functional-algorithms.en.md), version 1.4
- Ids added: FA-RUL-21 (error-code condition, closes Q-FA-15), FA-RUL-22 ("given" per operand), FA-RUL-23 (partial condition), FA-RUL-24 (code spans, escaping), FA-RUL-25 (distinct fact ids). FA-RUL-17 changed (entity lookups only). Q-FA-14, Q-FA-15 rows: resolved.
- ACs: AC-167..AC-172.
- Appendix A.4: round 13 row (scoped estimate), points 12-14 (round 13, slices 23-26, track closed). Change note extended.

## GA (code-wiki-generation-algorithms.en.md), version 1.4
- Wave Y14 in checks 10, 12, 18, 19; wave Z1 in §9 (roll-up and repo summary use real directory). Q: none.
- ACs: AC-173..AC-177 (after FA's, one ordered namespace; §13 intro updated).
- A.4: point 10 updated (replay 97->95, 41->36, limits), point 11 added (slices 14-16 by grep), intro lines updated. Change note extended.

## Unverified marks
- Added: FA A.4 point 13 (no full audit after X9..Z2); GA point 10 (no live run after Y14); GA point 11 (slices 14-16 W not stated); GA check 18 limit marked author's call.
- Removed: GA §9 "(unverified: title and index-label change has no live run)" (slices 14-16 grep: 0 hits).
- Kept unchanged: GA check 10 mark about the Y13 extension (now has Y14 replay text beside it).

## Concerns
- Z2 shows the export checks are rule.guard facts; I wrote FA-RUL-25 for validation and guard facts.
- "Old element types" element count for round 13 left as "-" (not in sources).
- Round 13 audit read NW2 as model wording on a mis-cited rule; I state the merge/citation cause as the audit and Z2 do.
