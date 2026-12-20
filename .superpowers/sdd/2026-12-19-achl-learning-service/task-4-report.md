# Task 4 report: catalog, releases, risk classes, deployments and resolution

Status: DONE_WITH_CONCERNS
Commit: 780b4fb `feat(achl): release registry, risk classes, deployment CAS and resolution` (branch achl/t4, worktree achl-t4)

## Files
- Created `sample-code/app/achl/releases.ts`
- Created `sample-code/app/achl/resolve.ts`
- Created `sample-code/tests/achl/releases.test.ts`
- Created `sample-code/tests/achl/resolve.test.ts`
- `db.ts` unchanged. No catalog bytes copied (Task 4 has no catalog store; seeds stay as recorded by seedAchl).

## RED (before implementation)
`npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts`
Both files failed to load: `Cannot find module '../../app/achl/releases.js'` (and the same for resolve). Expected, since neither module existed.

## Implementation check
- `npm.cmd ci` in sample-code: installed, 0 vulnerabilities.
- `npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts`: 2 files, 30 tests, all pass.
- Full `npx vitest run`: 19 files, 336 tests, all pass (run before a final cosmetic edit).
- Final targeted re-run after that edit: 30/30 pass.
- `npm.cmd run typecheck` / `npx tsc --noEmit`: exit 0, no errors.

Two test bugs found during GREEN and fixed (not implementation bugs):
1. The diffReleases test used manifest skill `s2` while the item id was `s2@1`. Test data now matches (`skill: "s2@1"`).
2. A failing assertion skipped `db.close()`, so Windows could not remove the temp dir (EPERM). The test now closes in `finally`.

## Coverage of the brief
- `classifyRisk`: one row per listed kind, the R3 flags, empty → UNKNOWN, unknown kind → UNKNOWN, R1+R3 → R3, UNKNOWN+R1 → UNKNOWN, UNKNOWN+R3 → R3, R0+R2 → R2.
- `cohortBucket`: stable across calls, always 0..99 over 500 run ids.
- Resolution: a revoked canary is skipped and falls back to the cell stable (revision reported).
- Refusal: `NO_AUTHORIZED_RELEASE` when nothing is authorized; general release fallback.
- `casDeployment` concurrent promote: two calls with expectedRevision 0 give exactly one `ok` (revision 1); the loser gets `{ok:false, conflict:true}`.
- `revokeItem` suspends referencing releases; unrelated stable release untouched.
- `finalDecision` precedence: policy-invalid + R3 → hold; R3 → reject; R2 + eligible → review; R1 + eligible → eligible with allowAutoPackage and officialCoverageContributed; UNKNOWN → hold.
- `recordAssignment` writes the row.
- `cellKey`: 32 hex chars, deterministic, changes with profile.

## Decisions I made (brief/spec were silent)
- **Scope**: single `RELEASE_SCOPE = "default"` (same as receipt.ts, with a ponytail comment).
- **Widening diffs**: `diffReleases` emits `tool_expansion` (a child active tool not in parent active) and `limits_expansion` (any limit looser). Neither is in the brief's table, so both fall to `classifyRisk`'s default and become UNKNOWN (hold). Tighter limits → `context_bounds`; a tool-list narrowing → `visibility_reduction`.
- **Item approval**: `diffReleases` ignores items already in `parent.itemIds`. Approved new items → `approved_fragment`; unapproved → `new_prompt` (kind prompt) or `novel_text`. A skill switch to an approved skill → `workflow_choice`.
- **Release statuses**: `candidate, evaluating, held, review, rejected, canary, stable, suspended, retired` (from spec §4.3). "Live" for resolution means `canary` (candidate arm) or `stable`. Revocation sets `suspended`.
- **General release**: an `achl_release` row with `cell = 'general'` and status `stable` (newest wins).
- **Image baseline**: `achl_meta` key `baseline:<cell>`, value = digest, must be `stable`. No schema change; db.ts untouched.
- **Revision**: a cell with no deployment row reports revision 0. casDeployment with expectedRevision 0 inserts the row at revision 0 (INSERT OR IGNORE, random cohort_salt, percent 0, threshold_profile `production`) and then runs the same guarded UPDATE, so both paths share one CAS.
- **cohortBucket**: FNV-1a over the UTF-8 bytes of `${salt}:${runId}`. Identical to a charCodeAt loop for ASCII ids. Python parity should be checked if run ids can be non-ASCII.
- **finalDecision reason codes**: R3 appends `R3_NO_ACHL_PACKAGE` and UNKNOWN appends `UNKNOWN_DIFF_HOLD` to the evidence's `reasonCodes`. Policy-invalid keeps the evidence reasons unchanged.
- **EvidenceDecision shape**: mirrors `learner/achl_learner/qualify.py` return fields (`decision`, `policyValid`, `evidenceSource`, `reasonCodes`, plus optional `preservedOriginalVerdict`, `suspendActiveCanary`, `fallbackToPreviousRelease`, `retryScheduled`, `fetchedRestrictedAssets`). `QualificationReply` is that minus `policyValid`, with `decision` widened to include `review`, plus `riskClass`, `allowAutoPackage`, `officialCoverageContributed`.
- **Audit actor**: `revokeItem` writes actor `"system"`.
- **`createRelease`**: takes the `riskClass` from the draft (computed by the caller), because it has no parent to diff against. Status is always `candidate`.

## Concerns
1. **Branch name**: the global constraints say `feat/achl-learning-service`, but the brief and worktree say `achl/t4`. I committed on `achl/t4`, the worktree branch.
2. **Parity**: `EvidenceDecision` must match the Python shape exactly for the later parity check. I used qualify.py's field names; I did not see a separate field list in the brief.
3. **Unspecified widening behaviour**: `tool_expansion` and `limits_expansion` are my additions (see above). If the spec intends a different outcome for widening, that mapping changes.
4. `ponytail:` shortcuts left: linear scan in `revokeItem`; single scope.

## Fix round 1

Base 780b4fb. RED first: new `releases.test.ts`/`resolve.test.ts` against the old code → `Tests 40 failed` (e.g. `TypeError: child.items is not iterable`, missing exports). GREEN after fix: both files 71 passed; full `npx vitest run` → 19 files / 377 tests passed; `npm run typecheck` clean.

- **I-1 diffReleases default-deny** (`releases.ts`): now `diffReleases(db, parent, child)`. Every manifest field compared: tools (any tool new to parent active ∪ deferred, or deferred→active move → `tool_expansion`; only removals → `visibility_reduction`), limits over the key union (missing = unbounded, non-numeric = expansion; up → `limits_expansion`, down → `context_bounds`), checks (`checks_removed`/`checks_added`, both UNKNOWN), family/profile/image/policy change → `identity_change` with authorityExpansion (R3), prompt/skill/lesson ref absent from item set → `unresolved_item_ref` (UNKNOWN), any other differing manifest key (incl. `schema`, unknown fields) → `unclassified_manifest_field` (UNKNOWN); only the `release` label is ignored. Tests: both reviewer probes (UNKNOWN, never R0/R1), each diff kind, tool/limit/identity/checks/unknown-field tables.
- **I-2 items vs itemIds, DB approval**: `DraftItem.approved` removed. `resolveItems` (used by `createRelease` and `diffReleases`) throws `items and itemIds differ`, `revoked item`, `item kind mismatch`; approval/kind come from `achl_catalog_item` (absent or non-approved = new text → `novel_text`/`new_prompt`); code/plugin → R3; other kinds → UNKNOWN. Tests: mismatch, revoked, pending/ghost items, DB-sourced code kind, draft-only plugin.
- **I-3 general arm**: `registerCell`, `authorizeGeneral(db, cell, releaseId)` (meta `general:<cell>`; requires registered cell, release in `general` cell, family/profile/image/policy match, and template revision present in `achl_template`). `resolve.ts` serves general only with that row, a stable general release and re-checked manifest match. Tests: unauthorized skipped; legal-family release never reaches an office cell (authorize refuses, forged meta row skipped); profile/image/policy mismatch; bad revision/unregistered/non-general; suspended skipped. Limitation: the manifest carries no template revision, so revision is validated at authorize time against `achl_template` only.
- **I-4 scope**: `SEED_SCOPE` exported from `fixtures.ts`; `RELEASE_SCOPE = SEED_SCOPE` (`local`). Tests assert releases/deployments/catalog rows all scope `local`; revoke test asserts catalog item status `revoked`.
- **I-5 seeding**: `storeFragment` (atomic temp+rename, existing blob content-checked, throws `catalog blob corrupt`), `SEED_TOOLS`, `SEED_LIMITS`, `seedCellIdentity`, `seedBaselineReleases(db, dataDir, rootDir?)` (verifies each seed fragment sha256 vs catalog row, stores blobs, builds package via `buildPackage`, creates/stabilises release, `baseline:<cell>` meta, deployment revision 1; idempotent, never resurrects suspended). Tests: fresh DB + seedAchl + seed → all 5 cells resolve `stable` revision 1, blobs named by sha, idempotent re-run, sha-mismatch refused, narrowed/alt-skill arm diffs R0/R1.
- **M-4** revokeItem suspends only candidate/evaluating/review/canary/stable (held/rejected/suspended/retired kept). **M-6** `recordAssignment` uses `nowMs()`. **M-7** `casDeployment` throws `unknown deployment column: <k>` (uses `Object.hasOwn`). **M-8** tests added: baseline arm, bucket ≥ percent → stable, context_bounds/limits_expansion/novel_text/new_prompt via diffReleases, finalDecision non-eligible+R1, internal_only coverage false; DBs closed in `afterEach`.

Author's calls (seed):
- Full tools (all families) = `read, write, edit, grep, find, ls`. Narrowed: professional `read, write, edit, grep, ls`; legal `read, write, grep, find, ls`; office `read, write, grep, ls`; web `read, write, edit, ls`; code `read, edit, grep, find, ls`.
- Limits (turns/repairs/delegates/toolCalls): professional 20/1/0/60; legal 20/1/0/60; office 24/1/0/80; web 16/1/0/50; code 30/1/0/100.
- Seed cell identity: profile `production`, image `achl-image:1`, policy `default-policy`, language from template; baseline risk class R1; skill = first seed skill per family.

## Fix round 2

Files: `sample-code/app/achl/releases.ts`, `resolve.ts`; tests `tests/achl/releases.test.ts`, `resolve.test.ts`, new `tests/achl/release-helpers.ts`.

- **N-1** `seedCellIdentity(t, env)` / `seedBaselineReleases(db, dataDir, env, rootDir)` take `SeedEnv {image, profile?, policy?}`. Image = `Settings.achlImage`. Profile/policy have no runtime source yet (Rust checks `route.profile_id == manifest.profile`, `route.policy == manifest.policy`; the RouteBinding is built at launch), so `ACHL_PROFILE="production"` / `ACHL_POLICY="default-policy"` are exported from releases.ts as the single pair the seed and the launch-time route binding must share. Test: settings-built key (loadSettings().achlImage + constants) resolves `stable` on a fresh DB and manifest carries those values.
- **G-1** `diffReleases` loads the parent from the DB by `child.parent` (must equal passed parent: else `parent_mismatch`), requires `child.cell === parent.cell` (else `cell_change` R3), `parent.digest === achl_deployment.stable_digest` for the child's cell (else `parent_not_stable` UNKNOWN), a registered cell identity (else `unregistered_cell`) and manifest == identity (else `identity_change` R3). `createRelease` rejects unregistered cell / mismatching manifest (non-general) and computes `riskClass` itself from the DB parent (draft value only for roots). New `liveRelease()` used by all three resolve arms (stable, canary, baseline): release must belong to the cell, have the status, and match the cell identity. Tests: probe C, held/rejected wide parent, wrong DB parent, resolve mismatched-manifest/other-cell stable and canary.
- **G-2** `createRelease(db, draft, dataDir)`: reads `data/packages/<digest>/manifest.json`, requires sha256(bytes)==digest and equality with `draft.manifest`; each `DraftItem.sha256` must equal the catalog row and an `items/<sha>.md` file with that hash. Tests: forged digest, on-disk manifest differs, bad item sha, missing package.
- **m-1** role field must reference an item of the same kind (`role_kind_mismatch`, UNKNOWN). **m-2** `registerCell` asserts `cellKey(identity)===cell`. **m-3** `authorizeGeneral` finds the template by revision + body.family + body.language (not id==family); test renames the template id. **m-4** unclassified-field check uses own keys (`Object.hasOwn`), own `__proto__` => `unclassified_manifest_field`.
- RED: before the fix `releases.test.ts` failed to import and resolve.test failed 3 cases (+ 11 releases cases once imports resolved). GREEN: `npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts` -> 82 passed; full `npx vitest run` -> 19 files, 388 passed; `npm run typecheck` clean.

## Fix round 3
1. Root draft risk (releases.ts createRelease): riskClass from the draft is honoured only for bootstrap (GENERAL_CELL, or cell with no achl_deployment row); any other root (parent null) is forced UNKNOWN. Test `r3-1`. RED: expected 'R0' to be 'UNKNOWN'. GREEN after fix.
2. diffReleases now diffs against the DB row (`parent = dbParent ?? passed`); digest-mismatch still reported. Test `r3-2` (forged manifest, correct digest). RED: diff was [] (no tool_expansion). GREEN after fix.
3. G-2 item-missing test now writes a full package via `create`, deletes `items/<sha>.md`, removes the row, and asserts `/package item missing/`. Passed immediately (test-only fix; branch is now exercised).
Commands: `npx vitest run tests/achl/releases.test.ts tests/achl/resolve.test.ts` -> 84 passed; full `npx vitest run` -> 19 files, 390 passed; `npm run typecheck` clean.
