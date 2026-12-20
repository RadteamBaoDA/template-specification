# Task 4 — fix round 1 findings (review base 0714b2b, head 780b4fb)

Spec: §6.1 (fragments by sha256 under data dir), §6.2 (Unknown diffs hold; seed catalog carries full + narrowed tool lists and default limits), §6.3 (reject revoked or incompatible), §7.3 (one scope `local`); [A] FR-REL-04, FR-REL-06, FR-SCP-01.

## Important
I-1 (+ automated security HIGH) `releases.ts:107-130` diffReleases not exhaustive — probe: child adds `bash` to `deferred`, sets `checks: []`, switches skill → R1 (auto-canary eligible); skill switched to an id not in items → R0. RULING default-deny: compare EVERY manifest field.
  - Any tool new to parent active ∪ deferred (in child active OR deferred) → `tool_expansion`; delegates/limits increase → `limits_expansion` (both UNKNOWN/hold or R3 per classifyRisk table).
  - Removed checks, changed family/profile/image/policy → R3 or UNKNOWN entry (never R0-R2).
  - skill/prompt/lesson id changed and the referenced id missing from the classified item set → UNKNOWN.
  - Any manifest field difference not explicitly classified → UNKNOWN.
  Tests for each case incl. the reviewer's probe cases (expect UNKNOWN or R3, never R0/R1).
I-2 (+ automated security MEDIUM) items vs itemIds + caller-trusted `approved`: derive the classified item set from `itemIds`; reject drafts where `items` and `itemIds` differ; look up approval status, revocation and kind from `achl_catalog_item` in the DB instead of the caller flag; code/plugin item kinds → R3; revoked items → reject. Tests.
I-3 `resolve.ts:47-50` general release served to every cell with no compatibility/authorization. RULING: the general arm requires an explicit authorization row (achl_meta key `general:<cell>` = release id, written only by an admin/seed function you add, e.g. `authorizeGeneral(db, cell, releaseId)`) AND manifest family/template revision/profile/image/policy match the cell; otherwise skip the general arm. Tests: office cell never resolves a legal-family general release; unauthorized general skipped.
I-4 `releases.ts:7,220` scope "default" vs seeds "local" (fixtures.ts:8 SEED_SCOPE): use one shared scope constant `local` (spec §7.3) for releases, deployments and catalog; revoke test asserts catalog item status.
I-5 (⚠️ owner assignment, RULING: this task owns it — spec §7 "releases.ts owns Catalog"):
  (a) fragment blobs: `storeFragment(dataDir, bytes) -> sha256` writing `data/catalog/<sha256>` (atomic, content-checked), and seeding copies each seed fragment from `sample-code/achl-seed/catalog/` verified by sha256;
  (b) seed full + narrowed tool lists and default limits per family (narrowed ⊆ template toolCeiling; only read, write, edit, grep, find, ls, update_plan; limits: turns/repairs/toolCalls — choose values, mark author's call in a comment);
  (c) `seedBaselineReleases(db, dataDir)`: per seed cell, a first stable release built from the seed catalog, the `baseline:<cell>` meta row, and deployment revision 1 — idempotent — so `resolveRelease` works on a fresh DB. Test: fresh DB + seedAchl + seedBaselineReleases → every seed cell resolves to a stable release.

## Promoted minors (RULING: cheap, correctness)
M-4 `revokeItem` (`releases.ts:226-228`) suspends only live/non-terminal releases; `rejected`/`held` stay as they are.
M-6 `resolve.ts:71` use `nowMs()`.
M-7 `casDeployment` patch keys filtered by `k in DEPLOYMENT_COLUMNS` (reject unknown keys with a named error).
M-8 tests: baseline arm; bucket ≥ percent → stable; context_bounds/limits_expansion/novel_text/new_prompt via diffReleases; finalDecision step 4 (non-eligible evidence + R1); internal_only → officialCoverageContributed false; DB close in try/finally.
