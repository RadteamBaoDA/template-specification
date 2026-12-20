### Finding Verdicts (ADDRESSED | NOT ADDRESSED, file:line)

1. **I1 single scope `local`: ADDRESSED.**
   - oneshot.ts:281 (gap), :706-709 (`achl_run`, now in a tx), :749 (`sandbox_ids` update) all use `SEED_SCOPE`. The `'default'` assignment mirror is deleted.
   - routeOf :534-535 and chargeOf :542-543 now filter on scope. routes-policy.ts:94-95 does too.
   - receipt.ts:7 `SCOPE = SEED_SCOPE`. model-roles.ts:7,12 default to `SEED_SCOPE`.
   - `grep "'default'"` over app/ returns only `DEFAULT_CELL` (receipt.ts:8,212).
   - The projector gets its scope from `o.scope` and its cell from the joined `achl_assignment.cell` (projector.ts:54-58,77). Buckets therefore land under `local` with the real cell.
   - Behaviour change beyond scope: none. model-roles only changes a default parameter. receipt.ts only changes the constant. routes-policy only adds `scope = ?` to an otherwise identical query. Every `achl_route`/`achl_route_price` writer in the tests now uses `local`. There is no production writer of `achl_route` (pre-existing).
   - The scope test (oneshot.test.ts:295-311) does sweep every table: it enumerates `sqlite_master … LIKE 'achl_%'`, checks each table that has a `scope` column (db.ts gives every achl table one), and runs after a verified run, a failed run, feedback and an upload. The `INSERT … achl_gap ('local',…)` "sanity" row proves nothing, but it does no harm.
   - oneshot.test.ts:102/:113 now filter on scope.
   - DEFAULT_CELL concern: the only production caller of `commitReceipt` is oneshot.ts:826, and it always passes `cell: plan.cell`. Even if the placeholder were hit, it would only reach `achl_gap.cell` through writeGap. Buckets and triggers take their cell from `achl_assignment`, never from the receipt. Acceptable.
2. **I2 RELEASE_MOVED: ADDRESSED.**
   - The loop at oneshot.ts:274-313 resolves → solve. `beforeLaunch` (:756-758) runs after `provisionAchl` and before connect/launch (:623).
   - `moved` (:824) skips `commitReceipt`, so no receipt and no outbox row are written.
   - The receipt-free path on the final attempt still does the following:
     - calls `deliver` (a failed card);
     - calls `grants.revoke` (:839);
     - sets `cleaning`;
     - runs `cleanup` (:848), which destroys the sandbox;
     - gets `finishSession` (:315) as failed `release_moved`;
     - releases the slot in the `startUserRun` finally (:229-231).
   - Between attempts it does the following:
     - `again` suppresses only delivery and `cleaning`;
     - revoke and destroy still run;
     - the `achl_run`/`achl_assignment` rows are deleted;
     - `sandboxIds` is reset.
   - The startup timer is per-ctx (:491), so both attempts share one 90 s budget.
   - Tests (oneshot.test.ts:250-276):
     - once: 2 provisions, both destroyed, verified, 1 receipt, 1 assignment;
     - twice: no launch, failed `release_moved`, 0 receipt/outbox/bucket, both destroyed.
   - The grant revoke and slot release on the moved-twice path are verified by reading the code; no test asserts them.
3. **I3 `done` stage: ADDRESSED.** finishSession (oneshot.ts:352) appends `achl.stage {stage:"done"}` before `store.finish`. Every outcome goes through it, including `early()` and the catch in `startUserRun`. Tests: :141, :166.
4. **I4 value checks on user runs: ADDRESSED.**
   - `VALUE_CHECKS` (oneshot.ts:161) are stripped from `requiredChecks` (:260-261) and listed as `NOT_CHECKED:<id>` in limitations (:341).
   - `CHECK_UNAVAILABLE` is in `EXCLUDED_CODES` (projector.ts:13) and is not in `CHECK_CODES`, so `classify` returns `excluded`. `triggers.ts` counts failures only from `outcome = 'failed'` (triggers.ts:74-77), and `meetsProfile` ignores `excluded`. So CHECK_UNAVAILABLE never counts as a trigger failure.
   - Test: oneshot.test.ts:278-286.
   - Implementer concern confirmed (fixtures.ts:115,188,215). lab_legal, workbuddy_web and workbuddy_code have only value checks, so `required=[]`, `evaluate` returns unavailable, and every user run on them ends `incomplete`/CHECK_UNAVAILABLE. That follows from the ruling, and the runs are excluded from learning. It is a product gap, not a defect (see Out-of-Scope).
5. **M1 scanOf: ADDRESSED.** oneshot.ts:925-930: an unlisted file is `scan_failed`, a listed entry passes through, and `pii_warn` keeps its findings. Test at :288-294.
6. **M2 content types: ADDRESSED.** files.ts:77-90,145-148 parse `[Content_Types].xml` (stored or deflate, ≤1 MiB) and refuse `macroEnabled|vbaProject|activeX`. An unreadable part fails closed. Test: files.test.ts:60-66 (3 hostile, 1 benign). A minor bypass is noted below.
7. **M3 file ↔ conversation binding: ADDRESSED (format-only, accepted).**
   - The upload header is validated (routes.ts:84-85). POST /runs validates the id (:118) and requires `f.conversationId === conversationId` (:134).
   - GET checks exact equality with the header and returns 404 otherwise (:96).
   - Outputs inherit the run's conversation (oneshot.ts:327), and POST /runs requires one. So another conversation cannot read or bind them.
   - A file with a null conversation can be downloaded only by a caller who sends no header, and it can never be bound to a run (a run requires a non-null id).
   - The conversation cannot be checked for existence because the sample has no conversation table. That is accepted.
   - Tests: routes.test.ts:156-186.
8. **M5 stop → cleaning: ADDRESSED.** oneshot.ts:210-215. onSandbox no longer flips the status back (:750). Asserted at oneshot.test.ts:197.
9. **M6 one tx: ADDRESSED.** oneshot.ts:706-709. `recordAssignment` is a bare insert (resolve.ts:65-69), so the transactions do not nest. There is no failure-injection test; that is Minor and acceptable.
10. **M7 UTF-8 deliverables: ADDRESSED.** oneshot.ts:401-416 use a strict `TextDecoder`, keep the 1 MiB cap and add `omittedDeliverables`. Test at :377-384. One nit is noted below.
11. **M8 feedback only for finished runs: ADDRESSED.** feedback.ts:21 returns 409 `run_not_finished` unless an `achl_receipt` exists. Receipts are never deleted (retention only nulls `projection`). Test: routes.test.ts:213-218.

### New Breakage in the Fix Diff (severity + file:line, or None)

No Critical or Important breakage.
- **Minor, files.ts:75,147.** `MACRO_TYPES` is a regex over the raw part text. Two things get past it:
  - a `[Content_Types].xml` encoded as UTF-16, which OPC allows;
  - XML character references such as `macro&#x45;nabled`.

  Defence in depth only: the vbaProject name check still applies. Upgrade path: refuse a non-UTF-8 BOM and decode `&#…;` before matching.
- **Minor, oneshot.ts:404 vs :405-411.** The cap check (`total + bytes.length > MAX` → `break`) runs before the UTF-8 decode. A large binary file that sorts early can therefore stop every later text file from being included, and it is not counted in `omittedDeliverables`. Fix: decode first, then apply the cap.
- **Nit, oneshot.ts:287.** On a retry, `stage("provisioning")` is emitted twice. Cosmetic.

### Out-of-Scope Observations (or None)

- Every user run on lab_legal, workbuddy_web and workbuddy_code ends `incomplete` (CHECK_UNAVAILABLE) until a user-side check config exists. These runs are excluded from learning signals, but users will never see a verified result for those templates. This needs a product decision or a spec open point.
- solve's assignment/run `tx` (oneshot.ts:706) sits outside the try block, so a DB error throws despite the comment "Never throws". This was pre-existing, and `startUserRun` catches it.

### Verdict — **Fix round:** All findings addressed, no new Critical/Important breakage
