### Task 4: Catalog, releases, risk classes, deployments and resolution

**Files:**
- Create: `app/achl/releases.ts`, `app/achl/resolve.ts`, `tests/achl/releases.test.ts`, `tests/achl/resolve.test.ts`

**Interfaces:**
- Consumes: `buildPackage` (Task 3), seeds (Task 2).
- Produces, all in `releases.ts`:
  - `cellKey(c: {scope; family; templateRevision; language; profile; image; policy}): string`. It is the sha256 of a canonical JSON, truncated to 32 hex characters.
  - `type RiskClass = "R0"|"R1"|"R2"|"R3"|"UNKNOWN"`.
  - `classifyRisk(diff: Array<{kind: string; transitiveExecutable?: boolean; authorityExpansion?: boolean}>): RiskClass`. Rules:
    - An empty diff gives `UNKNOWN`.
    - `transitiveExecutable`, `authorityExpansion`, kind `code` or kind `plugin` gives R3.
    - Kinds `visibility_reduction` and `context_bounds` give R0.
    - Kinds `approved_fragment` and `workflow_choice` give R1.
    - Kinds `novel_text`, `new_prompt` and `model_route` give R2.
    - Any other kind gives `UNKNOWN`. `UNKNOWN` stays unless a later entry is R3.
    - The result is the maximum over all entries.
  - `diffReleases(parent: ReleaseRow, child: ReleaseDraft): DiffEntry[]`. This produces the input to `classifyRisk` from catalog and status.
    - An item that is already approved becomes `approved_fragment`.
    - A new item text becomes `novel_text`, or `new_prompt` when its kind is `prompt`.
    - A skill switch between approved items becomes `workflow_choice`.
    - A narrowed tool list becomes `visibility_reduction`.
    - Tighter limits become `context_bounds`.
  - `EvidenceDecision` is the TS mirror of the Python shape in Task 14. `QualificationReply` is `EvidenceDecision` without `policyValid`, plus `riskClass`, `allowAutoPackage` and `officialCoverageContributed`, with `decision` widened to include `review`.
  - `finalDecision(risk: RiskClass, evidence: EvidenceDecision): QualificationReply`. This is the single combiner (see Task 15). Order:
    1. `evidence.policyValid === false` gives hold.
    2. R3 gives reject, reason `R3_NO_ACHL_PACKAGE`.
    3. `UNKNOWN` gives hold, reason `UNKNOWN_DIFF_HOLD`.
    4. If `evidence.decision !== "eligible"`, return the evidence decision.
    5. R2 gives `review`.
    6. Otherwise `eligible`, with `allowAutoPackage: true` and `officialCoverageContributed = evidenceSource === "official_and_internal"`.
  - `createRelease(db, draft): ReleaseRow`, with status `candidate`.
  - `setReleaseStatus(db, digest, status, actor, reasons)`.
  - `revokeItem(db, itemId)`, which suspends every release that references the item.
  - `casDeployment(db, cell, expectedRevision: number, patch): {ok: true; revision} | {ok: false; conflict: true}`.
  - `audit(db, entry)`.
- Produces, in `resolve.ts`:
  - `cohortBucket(salt: string, runId: string): number`. It is FNV-1a 32-bit over `` `${salt}:${runId}` `` (offset basis 2166136261, prime 16777619, `Math.imul`, `>>> 0`), mod 100.
  - `resolveRelease(db, cell, runId): {digest; arm: "candidate"|"stable"|"general"|"baseline"; revision} | {refused: "NO_AUTHORIZED_RELEASE"}`. Precedence is cell canary (when the bucket is below the percentage) → cell stable → general release → image baseline, skipping anything revoked.
  - `recordAssignment(db, {runId, cell, digest, arm, bucket, origin})`. It is inserted before dispatch.

- [ ] **Step 1: Write the failing tests.**
  - `classifyRisk` table: one row per kind above, plus mixed R1+R3 → R3, and UNKNOWN+R1 → UNKNOWN.
  - `cohortBucket("s","r1")` is stable across calls and is in 0..99.
  - Resolution order skips a revoked canary.
  - `concurrent promote: one wins`: two `casDeployment` calls with the same `expectedRevision` → exactly one `ok`.
  - Revoking an item suspends its releases.
  - `finalDecision` precedence: policy-invalid + R3 → hold, R3 → reject, and R2 + eligible evidence → review.
- [ ] **Step 2: Run** `npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts`. Expected: FAIL.
- [ ] **Step 3: Implement.** The CAS uses `UPDATE … WHERE cell=? AND revision=?` and checks `changes === 1`.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): release registry, risk classes, deployment CAS and resolution`.

