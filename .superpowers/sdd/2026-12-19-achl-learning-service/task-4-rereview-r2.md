### Finding Verdicts
- **N-1: seed cell identity placeholders don't match the runtime, so a settings-built cell key never resolves** — ADDRESSED. `seedCellIdentity(t, env)` / `seedBaselineReleases(db, dataDir, env, rootDir)` now take a `SeedEnv`. The image comes from `env.image`, and profile/policy default to the exported `ACHL_PROFILE`/`ACHL_POLICY` (releases.ts:556-566, 573, 586). This is the fallback the finding allowed when no runtime source exists; model-roles.ts and routes-policy.ts hold no profile/policy value. The test builds `ENV` from `loadSettings(...).achlImage`, asserts it is `agent-sample-achl:local`, builds the key from those values plus the constants, and gets `arm: "stable"` with a matching manifest (releases.test.ts diff 950, 992-1005). No other callers of the changed signatures exist in `app/`.
- **G-1: the gate is relative to a caller-chosen parent and ignores the draft's cell** — ADDRESSED for every listed sub-item, but see the Important item below:
  - The parent is loaded from the DB by `child.parent`; a missing parent or a different digest gives `parent_mismatch` → UNKNOWN (releases.ts:148-149).
  - A cell move gives `cell_change` (authorityExpansion → R3) (:150).
  - The parent must be the cell's `stable_digest`, else `parent_not_stable` → UNKNOWN (:151-154).
  - An unregistered cell gives `unregistered_cell`; a manifest that does not match the identity gives `identity_change` R3 (:155-157).
  - `createRelease` rejects an unregistered cell or a mismatching manifest for non-general cells, and computes the risk from the DB parent (:275-286).
  - In resolve.ts, the canary, stable and baseline arms all go through `liveRelease`, which checks cell, status and identity (releases.ts:477-482; resolve.ts:34, 38, 51).
  - Tests cover probe C, a held wider parent, the wrong DB parent, a parent that does not exist, the draft's riskClass being overridden, and a mismatched or other-cell stable/canary not being served.
- **G-2: the classified manifest is not bound to the launching package** — ADDRESSED. `verifyPackage` (releases.ts:247-268) does three things, each with a throw on mismatch:
  - reads `packages/<digest>/manifest.json`;
  - requires `sha256(bytes) === digest` and JSON-equality with `draft.manifest`;
  - for each item, requires the catalog row's sha256 to equal `DraftItem.sha256` (when a catalog row exists; uncatalogued items are novel text, consistent with `resolveItems`), and requires an `items/<sha>.md` file with that hash.
  Tests cover a forged digest, an on-disk manifest that differs, a bad item sha and a missing package.
- **m-1: a role field must reference an item of the same kind** — ADDRESSED. Otherwise the diff gets `role_kind_mismatch` → UNKNOWN (releases.ts:179). The check runs even when the field is unchanged from the parent. Tested both ways (skill→prompt item, prompt→skill item).
- **m-2: `registerCell` asserts `cellKey(identity) === cell`** — ADDRESSED (releases.ts:461). Tested (resolve.test.ts diff 1288-1291).
- **m-3: `authorizeGeneral` looks up the template by family instead of the cell's template** — ADDRESSED. The template is now matched on revision + `body.family` + `body.language` (releases.ts:493-497). `CellIdentity` carries no template id, so this is the right reading of "the cell's template". `achl_template.body` is `JSON.stringify(Template)` (fixtures.ts:266), so it holds both fields. The test renames the template id and checks that a `fr` cell is refused.
- **m-4: an own `__proto__` key must be unclassified, using own keys** — ADDRESSED. An own `__proto__` key → `unclassified_manifest_field`, and the values are compared via `Object.hasOwn` (releases.ts:216-219). The test builds an own `__proto__` through JSON.parse and asserts UNKNOWN.

### New Breakage in the Fix Diff
- **Important — releases.ts:281-286 (`createRelease`): a root draft still chooses its own risk class.** The fix sets the rule "a draft's own riskClass only counts for a root" (comment at :271). Any caller can send `parent: null` with `riskClass: "R0"` into a registered cell that already has a stable deployment. The manifest only has to match family/profile/image/policy; tools, limits, checks and items can all be wider. That root is then stored as R0 without any diff. `finalDecision("R0", eligible)` gives `eligible` with `allowAutoPackage: true`. This is the same caller-chosen-gate bypass that the G-1 ruling was meant to close, reached through a null parent instead of a chosen parent.
  - Fix: honour `draft.riskClass` only for the bootstrap case, i.e. a GENERAL_CELL draft or a cell with no `achl_deployment` row yet (the seed path). Force `UNKNOWN` for any other root.
  - Test: a root R0 draft into a cell with a stable deployment is stored as UNKNOWN.
- **Minor — releases.ts:148-149, 158-159 (`diffReleases`): only the digest of the passed parent is checked.** The diff then reads `parent.itemIds` and `parent.manifest` from the object the caller passed in. A caller that passes `{...dbParent, manifest: wider}` gets a diff against the forged content. `createRelease` is unaffected because it passes the DB row, but `diffReleases` is exported. Fix: diff against `dbParent` (use `const base = dbParent ?? parent`).
- **Minor — releases.test.ts diff 831-833: the test labelled "item file missing from the package" writes no package at all.** It fails on the missing manifest, so the `package item missing` branch (releases.ts ~262-266) is never exercised.

### Out-of-Scope Observations
- `ACHL_PROFILE = "production"` must also become `RouteBinding.profileId` at launch, because Rust checks `route.profile_id == manifest.profile`. But routes-policy.ts treats `profileId` as the model under test (`modelUsed = profile.profileId`). One constant for every cell will clash with that once the launcher is written. The name also sits close to `ACHL_THRESHOLD_PROFILE` ("production"/"local"), which means something else. This is marked as an author's call; settle it in the launch task.
- The package digest covers only `manifest.json`. `verifyPackage` checks that the draft's items exist but not that the package holds no extra `items/*.md` files. This matters only if a later launcher derives catalog entries from the directory listing instead of the release's `itemIds`.

### Verdict
**Fix round:** All seven findings (N-1, G-1, G-2, m-1..m-4) are addressed as specified. The round is not clean: there is one new Important issue in the fix diff. `createRelease` still stores a caller-chosen risk class for root drafts (releases.ts:281-286), which leaves a residual of the G-1 gate bypass open. Fix that, plus optionally the two Minors, before closing Task 4.

Tests: the fix report names the covering tests and gives the command and results (82 passed for releases + resolve; 388 for the full suite; typecheck clean). I did not re-run them. The test bodies in the diff match the claimed coverage, apart from the mislabelled G-2 "item missing" case above.
