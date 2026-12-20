# OW6 review (176648f vs b513b6e): N-1, N-2, N-3

Spec: ✅  Quality: ✅ (approved, 0 Critical / 0 Important / 1 Minor)

## Checks
- Both arms use (assigned − absent): rollout.ts:410-411, identical formula.
- Zero divisor: guarded per arm (`> 0 ? … : 0`). Candidate all-absent has c.absent>0, so missingCheckDelta holds before opShort; stable all-absent gives stableOpRate 0, which cannot cause opShort, and countsShort still holds.
- Absent candidate runs still prevent expansion: rollout.ts:406 (`c.absent > 0` adds to missingCheckDelta, which holds at the guardrail step before opShort). Unchanged.
- Test 400→100: interrupted still gives candidate op 100/200 = 0.5 vs stable 1.0, so the opShort hold is still exercised; the quality rate stays 1.0, so the scenario is kept. Seeding is in one `tx`, and the 30s override is removed. The new N-1 test discriminates (10/11 vs 1.0; report says it failed pre-fix with percent 20).
- N-3 comments updated (rollout.ts:66-67, 74).

## Findings
- Minor: rollout.ts:32 comment still says "verified / assigned per arm"; now verified / (assigned − absent).
- Out of scope (pre-existing, known): a stable-arm absent still does not freeze expansion (FR-REL-05 "same rules for stable"); the fix only removes its effect on the op-rate gate.
