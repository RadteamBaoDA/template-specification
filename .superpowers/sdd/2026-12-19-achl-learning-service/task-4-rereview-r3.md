### Finding Verdicts (ADDRESSED | NOT ADDRESSED with file:line)

1. **Root draft picks its own risk class — ADDRESSED** (app/achl/releases.ts:283-286). A root (`parent === null`) keeps `draft.riskClass` only when `bootstrap` is true. `bootstrap` means the cell is GENERAL_CELL or the cell has no `achl_deployment` row. Every other root is stored as `UNKNOWN`. A non-null parent still goes through `classifyRisk(diffReleases(...))` (l.287-291). I checked the specific concerns:
   - **GENERAL_CELL spoofing:** not possible. `registerCell` (l.465-468) requires `cellKey(identity) === cell`, and `cellKey` returns a 32-hex sha256 prefix (l.25-35). So no registered cell can be named `"general"`. Any other unregistered cell is rejected at l.279.
   - **Deployment row present but not stable:** `bootstrap` checks whether the row exists, not `stable_digest`. A cell whose row has a null or non-stable digest therefore forces `UNKNOWN`. Good.
   - **Same transaction:** no. `createRelease` opens no `tx`. The bootstrap SELECT (l.285) and the INSERT (l.295) are separate statements.
     - In one process this cannot be exploited. `DatabaseSync` is synchronous and nothing awaits between the two statements, so nothing can run in between.
     - Across connections, the only thing that creates a deployment row is `casDeployment(expectedRevision 0)`. Its only app caller is the seed (l.628), which runs right after it creates its own root. A root that races in before that row appears is no different from one created a moment earlier in the same pre-deployment window. The race does not widen what the finding allowed.
   - **Residual, within the finding's own prescription:** a cell that is registered but has no deployment row still accepts a caller-chosen class for any root. In the app this state normally exists only for a moment inside `seedBaselineReleases`, between `registerCell` (l.593) and `casDeployment` (l.628). It can last if the seed throws in between, for example in `buildPackage`, `createRelease` or `setReleaseStatus`. Not blocking (see Out-of-Scope).
   - **Test:** `r3-1` (tests/achl/releases.test.ts:96-100) creates a root with wider tools and `R0` in a cell with a stable deployment, and asserts `UNKNOWN`. Before this fix the same input would have been stored as R0, so the test tells the two behaviours apart.

2. **Diff ran against the caller-passed parent — ADDRESSED** (app/achl/releases.ts:150-152). The function now uses `parent = dbParent ?? passed`. It falls back to `passed` only when there is no DB parent, and `parent_mismatch` is already recorded for that case (l.150), so the result is `UNKNOWN` (entryRisk default). Everything after that — the cell, stable, items, roles, identity, tools, checks and limits comparisons — reads the DB row. **Test:** `r3-2` (test:102-108) sends a forged parent with the correct digest and a manifest widened with `bash`. The child adds `bash`, and the test asserts `tool_expansion` and `UNKNOWN`. Against the forged manifest there would be no expansion, so this test also tells the two behaviours apart.

3. **G-2 "item file missing" test never reached its branch — ADDRESSED** (tests/achl/releases.test.ts:87-93). The test now writes the full package and deletes `items/<sha>.md`. It then removes the DB row so `createRelease` runs again, and asserts `/package item missing/`. That message comes only from releases.ts:267, after the manifest, digest and catalog-sha checks pass, so the intended branch is now exercised.

Focused run: `npx vitest run tests/achl/releases.test.ts` gave 69/69 passed. The working tree is clean afterwards and HEAD is still 29417e2.

### New Breakage in the Fix Diff (severity + file:line, or None)

None.

### Out-of-Scope Observations (or None)

- **Minor:** a GENERAL_CELL root is still created with any class the caller names, and it skips the identity check (releases.ts:277, 285-286). The finding prescribed exactly this. Serving still needs the admin step `authorizeGeneral`. However, nothing stops a general release's stored `riskClass` from later being passed to `finalDecision`. When Task 15 wires up qualification, it should recompute the class or refuse general roots that are not admin-created.
- **Nit:** the bootstrap check could rely on "registered cell, no deployment row" lasting past a failed seed (see Finding 1). Two possible fixes: wrap the per-cell part of `seedBaselineReleases` in `tx`, or make the bootstrap condition "the seed's own call" — for example an explicit `seed: true` internal argument instead of a state check.
- **Nit:** `createRelease` has no surrounding `tx`, so the check-then-insert is not atomic across connections. This is harmless today (see Finding 1).

### Verdict — **Fix round:** All findings addressed, no new Critical/Important breakage
