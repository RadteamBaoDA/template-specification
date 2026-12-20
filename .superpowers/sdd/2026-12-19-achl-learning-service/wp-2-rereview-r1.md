# WP-2 re-review, fix round 1 (4839464..2106b0b, branch achl/wp2)

Reviewer: analyst (read-only, scoped to F-1..F-4 and the fix diff). Suites not re-run (report: tsc clean, vitest 800/800).

## Findings

| # | Verdict | Evidence |
|---|---|---|
| F-1 | **FIXED** | See below. |
| F-2 | **FIXED** | `fence()` checks `Number.isInteger` first, then compares: 1.5 / 0.5 → `INVALID_*`. Test lease is gen 2 / epoch 1, so 1.5 < 2 and 0.5 < 1 returned `STALE_*` before the fix: the test fails without it. Non-number / NaN still give `INVALID_*` (same as before). |
| F-3 | **FIXED** | Comment now matches `tick` (`verified / (assigned − absent)`). |
| F-4 | **FIXED** | `vi.waitFor(..., { timeout: 4000 })`. |

### F-1 detail

- **Fresh pending (<24 h) never advances:** `ledgerFor` puts it in `pending`, `tick` sets `monitoringPending`, `evaluateStage` returns `hold MONITORING_PENDING` before the guardrail/op/data checks, so neither `stage_advance_eligible` nor promote at 100 % is reachable. Either arm's pending holds.
- **Fresh pending never reverts by itself:** the check sits after `MONITORING_MISSING`, and pending rows are no longer in `receipted`, so they cannot make `monitoringMissing`. Reverts still happen for independent reasons (quality decline, `STAGE_HOLD_TIMEOUT_7D` on short counts/op rate, a different missing row), which is correct.
- **>24 h pending counts as missing:** `o.created_at > now − 24h` fails, the row goes to `receipted`, has no bucket run, `completed > c.runs` → `MONITORING_MISSING`, and `MONITORING_MISSING_7D` at ≥168 h. Same for the stable arm.
- **Trustworthy age:** `achl_outbox.created_at` is written once, server clock (`nowMs()`), in the same transaction as the receipt (`receipt.ts:342`). It is the only INSERT into `achl_outbox`; nothing UPDATEs `created_at`; the receipt PK `(scope, run_id)` means replays return before the insert. B10 busy retries only skip the in-memory attempt count (`projector.ts drain`), so they cannot reset the age. B10 endless retries are now bounded: after 24 h the row reads as missing. Retention's 7 d `RAW_EXPIRED_UNPROJECTED_GAP` marks the row processed → still receipted-without-bucket → missing (consistent).
- **Quality / op gates unchanged:** pending rows still fall through to the verified/cancelled/failed/interrupted counts (no `continue`), exactly as at 4839464; only the `receipted` split changed.
- **SQL binding:** placeholders are `created_at > ?`, `lease_expires_at > ?`, scope, cell, digest, since; `.all(now − PENDING_MAX_MS, now, RELEASE_SCOPE, cell, digest, sinceMs)` matches.
- **Tests fail without the fix:** at 4839464 the pending row made `receipted = 99 = bucket runs`, no missing, gates met at 169 h → advance to 20 %. Test 1 asserts 5 % (fails before), test 2 asserts `suspended` (fails before). Test 3 guards the no-pending advance path.
- **`MONITORING_PENDING` registration / AR-1:** constant string, no user data (AR-1 safe). Hold decisions are not persisted or audited by `tick` (only revert/advance/promote write audit), so no DB CHECK, enum or audit allowlist sees it; `db.ts` has no reason CHECK for rollout reasons; no UI mapping or reason registry references rollout hold reasons (grep across the worktree: only `rollout.ts`, `contract/rollout.ts`, tests, the plan). `contract/rollout.ts stage()` never sets `monitoringPending`, so its `startsWith("MONITORING_MISSING")` → `frozen` mapping is unaffected (pending unreachable there).

## New issues (all Minor, none blocking)

| # | Sev | Where | Issue |
|---|---|---|---|
| N-1 | Minor | `app/achl/rollout.ts:79-80` | `LedgerCounts.receipted` comment still says "outbox row is processed (hence a projected bucket run)"; it now also includes rows pending >24 h (missing). The `pending` comment below says it, so only a wording drift. |
| N-2 | Minor | `tests/achl/rollout.test.ts` F-1 test 2 | Asserts only `suspended`, not the reason; an audit check for `MONITORING_MISSING_7D` would pin the path. Current setup rules out the other revert reasons, so it is not a false pass today. |
| N-3 | Note (owner call) | `evaluateStage` | Sustained projector lag (a fresh pending row at every tick, each processed within 24 h) holds past 168 h without reverting. FR-REL-03 says "revert after seven days at one stage"; the pre-existing `RESOURCE_OR_MISSING_GUARDRAIL` hold has the same property, and in-process pending needs the inline projection to fail (it runs synchronously right after commit), so exposure is low. Not introduced as a regression. |
| N-4 | Note (out of WP scope) | `rust-lightweight-agent/benchmarks/achl/mock-contract-driver.mjs:155-168` | The mock contract driver mirrors the old fence: fractional generation/epoch below current → `STALE_*`. No fixture exercises it, so no divergence today. |

## Verdict

**Clean** — F-1..F-4 fixed, no new breakage. N-1/N-2 can ride along in any later round; N-3 is a spec-owner question.
