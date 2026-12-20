# OW3 review — bcdfc41..9dfad0d (branch achl/ow3)

Reviewer: read-only task review (spec compliance + code quality). I read the brief, the common rules, the report, the full diff and the surrounding code in `.worktrees/achl-ow3/sample-code`. I re-ran no test suites. I checked p95 quantisation with a one-line node script that uses the same edge formula.

## Verdicts

- **Spec verdict: ✅.** Every brief item is delivered:
  - the cell profile is `<providerId>/<modelId>@<routeRevision>` and `ACHL_PROFILE` is gone;
  - each qualified latest-revision route seeds its own cells;
  - with no qualified route nothing is seeded;
  - a study's solver is `cellSolver(cell)`, and `startable` filters out cells whose route was un-qualified or revised;
  - N-5 merge, revision bump, multi-provider, 422 and the 32 cap are in;
  - the geometric ×1.05 bins run 64 to about 269k and store counts only;
  - legacy rows are read as coarse;
  - the p95 test passes at 1.12× (gate fires) and at 1.05× (gate does not fire).

  The Rust contract still holds: `routeBinding.profileId = m.profile`, and achl.rs:437/1032/1262 only compare strings. Two adjacent gaps are flagged below as Important.
- **Quality verdict: changes required.** Counts: 2 Important, 6 Minor, 0 Critical.

## Adjudication of the implementer's concerns

1. **"production" cells orphaned without migration.** Accepted. The old profile was a placeholder and never a real route, so FR-MDL-03 supports a fresh baseline per real profile. The orphaned cells get no studies (`startable` is false because `cellSolver` is null), and no user run resolves to them. Re-keying would touch every table keyed by cell hash, which is not worth it for the sample app. One gap remains: the README has no upgrade note (Minor M-5).
2. **A user run on a route with no seeded cell is refused as NO_AUTHORIZED_RELEASE.** Accepted. It is reported: an `achl_gap` row is written, so "no learning, reported" is met. An ACHL user run cannot run without a package. Today the only realistic way to reach this state with a *qualified* route is a provider model edit, which is finding I-2. Once I-2 is fixed, that case becomes "route not qualified for this model" and the ruling is consistent.
3. **412 `solver_unpinned` semantics changed.** Accepted. The code now means "this cell's pinned profile is no longer a qualified latest route". It is naming only, and the README and test I-5 document it.

## Findings

### Important

**I-1. A rollout or sweep can run on a different route revision than the cell's pinned profile (race).**
- Where: `app/achl/oneshot.ts:443` (cell from `input.profile.profileId`) and `:451` (`routeOf` = whatever is latest when the run starts).
- Problem: `internal-api.ts` checks `solverProvider(study.cell)` *before* `queued(...)`. The run itself can wait behind the learning slot for minutes. If an operator PUT bumps the route revision in that window (for example a price edit), the run gets a grant for rev N+1, which passes `enforce`. The run is then recorded against the rev-N cell and charged at the rev N+1 price. That breaks "a study's solver = its cell's profile" and the FR-MDL-02 binding of route and pricing revision to the evaluation record. The same gap exists in `runSweep` across its loop. Separately, nothing checks that the caller's `profileId` matches the package. `tests/achl/sweep.test.ts:61` passes `profileId: "local"`, so its eval rollout is recorded on a phantom, unregistered cell, and the "eval does not trigger" assertion is weaker than it looks.
- Fix: in `runFixture`, after `routeOf`, add the following, then make `sweep.test.ts:61` pass `ident.profile` / `routeProfile(provider.id, "m1", 1)`:
  ```ts
  if (routeProfile(provider.id, provider.model, route.revision) !== input.profile.profileId || pkg.manifest.profile !== input.profile.profileId) throw new Error("solver_unpinned");
  ```
  Internal-api already maps thrown errors, so map this one to 412.

**I-2. A provider model edit silently "qualifies" a new profile (FR-MDL-02: "invalidate qualification on observed model … drift").**
- Where: `app/achl/releases.ts:628` (`qualifiedRoutes`).
- Problem: `achl_route.qualification` is attested per provider and revision, but `qualifiedRoutes` joins the provider's *current* `model`. If an operator edits the provider's model in the UI (`store.ts:251`), no route revision is bumped, and `<p>/<newModel>@<rev>` counts as qualified:
  - the next boot seeds cells for it and studies start on a model nobody qualified;
  - until that boot, user runs on it hit NO_AUTHORIZED_RELEASE.

  Old cells are correctly unpinned, which is better than the pre-change behaviour, so this is a gap the change exposes rather than a regression.
- Fix: record the attested model at qualification time and require it to match. Add a nullable `model_id` column to `achl_route`; `admin.ts` PUT writes `prov.model`. `qualifiedRoutes` then adds `AND (r.model_id IS NULL OR r.model_id = p.model)`, which keeps direct-insert test and e2e rows working. A model mismatch should also bump the revision on the next PUT, since it is a `termsChanged` term. `db.ts` is outside OW3's file scope, so coordinate this change, or accept it as an explicit follow-up open point.

### Minor

**M-1. A study can still be created for an unpinned cell.**
- Where: `app/achl/internal-api.ts:382` (`POST /internal/achl/studies`).
- Problem: `startable` (and so `cellSolver`) filters only the trigger *listing*. `study_create` searches the unfiltered `triggers()`, so a studyKey obtained before an un-qualify or revision still admits a study. That study then holds the cell's live-study slot until its lease lapses. No money is spent, because rollouts answer 412.
- Fix: after the `ident` check, add `if (!cellSolver(db, t.cell)) throw new ApiError(412, "solver_unpinned");`.

**M-2. Legacy open bin is mapped to the new open bin (representative about 269k); the old representative was 128k.**
- Where: `app/achl/projector.ts:36`.
- Problem: a legacy row inside a canary window more than doubles that arm's p95 when its p95 falls in the old open bin. That can fire or mask the gate. The brief says to map each legacy bin to its upper bound, and the old code used 128k as the open bin's stand-in.
- Fix: in `normalizeHist`, map the legacy last bin with `binOf(128_000)` instead of `HIST_BINS - 1`.

**M-3. Quantisation band.**
- Where: `app/achl/rollout.ts:159` (`p95Ratio`).
- Problem: with 5 % bins and a ratio of bin upper bounds, a true ratio in (1.05, 1.10] can read as 1.1025 and fire the gate. A true ratio in (1.10, 1.1025) can read as 1.05 and not fire. Checked: 1.08× and 1.09× fire for some token levels. 1.05× never fires and 1.12× always fires, so the brief's test holds. The error is conservative (the stage is held, never advanced wrongly).
- Fix: no code change needed. Add a `ponytail:` note next to `BIN_TOKENS` naming the ±1-bin band and the upgrade path (log-interpolate within the bin, or use bins of 1.025 or finer).

**M-4. Script solver choice.**
- `scripts/achl-live-loop.ts:60` uses `qualifiedRoutes(db)[0]`, but the precondition at `:181` checks `priced`. If the first qualified route has no price and a later one does, the preflight passes and the loop then runs on the unpriced route, so the first study answers 402. Fix: pick `priced[0]` and pass it into `buildSteps`, or apply the same filter there.
- `scripts/achl-traffic.ts:22` still throws `solver_unpinned`. Rename it to `no_qualified_route` to match `sweep.ts`.

**M-5. README has no upgrade note for orphaned `production` cells.**
- Where: `sample-code/README.md`, step 2.
- Fix: add one sentence. Cells created before this change (profile `production`) are kept for audit but no longer served or studied; each qualified route starts from a fresh baseline on the next boot or qualifying PUT.

**M-6. PUT /routes input looseness.**
- Where: `app/achl/admin.ts:431`.
- Problems:
  - `localOnly: "true"` or `1` is silently treated as `false`, and because that is a term change it can mint a new revision. Fix: `if (b.localOnly !== undefined && typeof b.localOnly !== "boolean") throw new ApiError(422, "invalid_localOnly")`.
  - `admin.ts:446` seeds baselines even while the emergency switch is off (`settings.achlEnabled === false`), unlike boot. Fix: add `&& settings.achlEnabled` to the seeding condition; the next boot or PUT seeds instead.
  - A price edit now bumps the revision. In-flight runs bound to the old revision are then denied with `route_drift`, where the old code deliberately kept the revision. This matches the brief and FR-MDL-02, but it is worth one README clause ("a price change ends in-flight runs and starts fresh learning").

## ⚠️ Cannot verify from diff

- **e2e (Playwright + scripted ACHL) was not run.** The report lists vitest, tsc and pytest only, and the owner's goal is "the e2e tests run". `scripts/e2e.ts:221` now seeds cells after inserting the route, and the user-run profile `<id>/scripted-model@1` matches the seeded one, so it should pass. It needs one `npm run e2e` (or the scripted ACHL variant) to confirm.
- **Learner (Python) and web UI.** Neither references a profile format (grep found nothing), and the learner treats `pm.profile` as opaque. No runtime check was done.
- **Pre-existing failing test.** `rollout.test.ts > applySafety > isolation violation fences immediately` hardcodes `NOW=2026-12-20T00:00Z`. I accepted the claim that it also fails on bcdfc41 without re-running it. It belongs to OW2's scope and should be fixed there (relative clock).
