# Task 11 — fix round 1 findings (review base 331cd64, head 06cb809)

Spec: design §4.1, §5.1, §6, §7, §11; [A] FR-DAT-02, FR-DAT-05, FR-LRN-01, FR-LRN-06, FR-MDL-05; AR-1.

## Critical
C-1 `app/achl/projector.ts:23-27` classify counts a failure only for outcome `failed`; real check failures end as `incomplete` + quality code (plan T10 step 7; design §4.1; FR-DAT-02 example `{"outcome":"incomplete","code":"OFFICE_COVERAGE"}`) and are rewritten to excluded/UNKNOWN. Fix: any terminal outcome (at least `incomplete` and `failed`) whose code is in the quality set (CHECK_CODES) counts as a failure; never rewrite a quality code to UNKNOWN. Test: `incomplete` + `OFFICE_COVERAGE` receipts drive a trigger.

## Important
I-2 `triggers.ts:178`, `budget.ts:38-45`: one `achl_charge_unknown` row blocks every future study in the scope forever; nothing reconciles or clears them; `erase(study)` leaves them. RULING: add `reconcileUnknown(db, studyId, usd | null)` (marks that study's unknown rows reconciled, recording the reconciled amount as a known charge when given). `admitStudy` denies with `BUDGET_EXCEEDED`/`NO_BUDGET_NO_PAID_WORK` only for unreconciled unknowns (FR-LRN-06 "reconcile unknown calls before rescheduling"); `remaining(studyId)` keeps its study-level null rule. `erase(study)` removes or reconciles its unknown rows. Tests: unknown blocks admission; after reconcile admission proceeds.
I-3 `budget.ts:70-82` + `proxy.ts:117-121`: `GrantStore.record` swallows onUsage throws, so a failed `charge` (bad amount, SQLITE_BUSY) is neither recorded nor marked unknown → free spend (FR-MDL-05). Fix: the hook catches the error and records an unknown charge as fallback (if that also fails, surface via a counter/log with no payload). Test.
I-4 `retention.ts:36-56` erasure lineage: suspend every release whose item_ids reference a suspended catalog item and every release whose parent chain includes a suspended release (design §6); write an `achl_audit` row per suspension decision (design §11); scrub erased fixture refs from `achl_lesson.fixture_refs`; add an `erase(fixture)` test.
I-5 `projector.ts:98-112` drain stops at the first throwing row and the timer `catch {}` hides it → queue stalls forever. Fix: per-row catch; after N attempts mark the row processed with an `achl_gap` (reason code, no payload) and increment a counter exposed by the module; never silently swallow.

## Promoted minors (RULING: correctness, cheap)
M-1 `receipt.ts:361` post-commit projection errors now propagate to the caller after the receipt is durable; catch them there (recovery via rescanCommitted / timer) so `commitReceipt` returns its committed result.
M-3 `budget.ts:74` `eval` grants are solver spend (design §4.2), not judge.
M-5 `projector.ts:24` verified code is `OK` (design §5.1, FR-DAT-02), not `NONE`.
M-6 `retention.ts:17-19` an unprocessed outbox row older than 7 d whose projection was nulled is marked as a gap (FR-DAT-05), not projected as usage-unknown.
M-7 `triggers.ts:196` natural-key unique violation → `STUDY_ALREADY_RECORDED`.
M-9 tests: needs_fixture test must call/assert the flag; no-free-text test covers `scope`; retention test asserts raw projection and assignment expiry.
P-1 (⚠️ item 2) `admitStudy` threshold profile: read the cell's `achl_deployment.threshold_profile` when present; the caller-supplied/default profile is only a fallback.
P-2 (⚠️ item 3) triggers must not count origin `eval` (study's own fixture rollouts) — exclude `eval` from trigger candidates; keep other origins.
