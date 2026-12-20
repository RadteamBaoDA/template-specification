# WP-2 report
Branch achl/wp2. Done: B9, B10, B12, B13, B14, B15, B16, B17, B18, rollout.ts:32 comment. Skipped: B11 (receipt.ts fence already returns INVALID_GENERATION for non-integer generation/epoch).
Tests: tsc clean; vitest 38 files / 796 tests pass; B17 test run 10x stable; B18 mutation (remove !s.scopeRevoked guard) now fails.
Notes: B14 uses status "reproduced" (+heartbeat) since "leased" is not an accepted PATCH status. B16 changed an existing test: held + failed gate now -> rejected.

## Fix round 1

- F-1: `ledgerFor` now counts receipts with a pending outbox row younger than 24 h in `pending` (not `receipted`); `tick` passes `monitoringPending` → `evaluateStage` holds `MONITORING_PENDING` (never reverts, never advances). A row pending >24 h counts as receipted-without-bucket, so `MONITORING_MISSING(_7D)` fires again; this also bounds B10 busy-retry. Tests in rollout.test.ts (169 h fresh pending → hold; >24 h → suspended; all processed → advance).
- F-2: `fence()` returns INVALID_GENERATION / INVALID_EPOCH for non-integers before comparing; test 1.5 / 0.5 in receipt.test.ts. contract/lifecycle fixture suite green.
- F-3: rollout.ts comment corrected. F-4: `vi.waitFor` timeout 4000.
- Verify: tsc clean; vitest 800/800.
