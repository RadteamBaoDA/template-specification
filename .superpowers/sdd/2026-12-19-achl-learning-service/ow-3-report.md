# OW3 report (branch achl/ow3)

Status: DONE_WITH_CONCERNS.

## Changes (all FIXED)
1. Cell identity = pinned profile `<providerId>/<modelId>@<routeRevision>` (releases.ts: `routeProfile`, `qualifiedRoutes`, `cellSolver`; `ACHL_PROFILE` removed).
   - `seedBaselineReleases` seeds every qualified latest-revision route (or the one `env.profile`). No qualified route = nothing seeded, user runs on an unseeded cell are refused as NO_AUTHORIZED_RELEASE (no learning, not an error).
   - manifest.profile == RouteBinding.profileId (`routeBinding` already uses `m.profile`); Rust only compares the strings (achl.rs:437, 1032, 1262), no format limits, so packages still load. Rust untouched.
   - userRun: cell from the provider/route actually used. runFixture: cell from `input.profile.profileId`. runSweep: loops qualified routes x templates.
   - Study solver = `cellSolver(cell)` (internal-api `solverProvider(cell)`); a cell whose route was un-qualified, revised or re-modelled is not `startable` (no triggers offered) and a stray rollout answers 412 `solver_unpinned`.
2. N-5 (admin.ts PUT /routes only): multi-provider allowed (no 409); omitted fields merge with stored row (incl. price); new `route_revision` when capabilities/region/localOnly/price change, in-place for pure qualification toggle; invalid price 422 even when `qualified:false`; capabilities capped at 32; qualified PUT seeds that profile's cells (skipped if catalog not seeded). Response adds `routeRevision`, `profile`.
3. p95: projector.ts geometric bins (edge_i = 64*1.05^i, 172 edges + open bin); `normalizeHist` maps legacy 5-bin rows to the bin of their upper bound; rollout.ts only touches `BIN_TOKENS`/`bucketSignals` histogram reading.
4. Scripts: achl-live-loop (first qualified route; precondition = priced qualified route), achl-traffic, e2e.ts (seeds cells after inserting the double's route). README updated.

## Tests
vitest 682 total, 681 pass, 1 fail; tsc clean; learner pytest 81 passed.
New: p95 1.12x holds / 1.05x advances (rollout.test), legacy hist, seed per qualified profile + cellSolver (releases.test), N-5 merge/bump/multi-provider/422 (final-fixes.test), I-5 rewritten (internal-api.test), sweep.
Failing test `rollout.test.ts > applySafety > isolation violation fences immediately`: pre-existing, fails identically on bcdfc41. It hardcodes NOW=2026-12-20T00:00Z for a grant expiry, and the real clock has passed it. Not mine, not fixed (OW2's rollout.ts scope).
Contract suite is part of the full vitest run (passed).

## Rulings
- Ruling: user run on a route with no seeded cell is refused (NO_AUTHORIZED_RELEASE gap) rather than lazily seeded — the proxy denies unqualified routes anyway — cost if wrong: an unqualified-route user run now fails earlier instead of at the proxy.
- Ruling: kept error code `solver_unpinned` (412) for "this cell's route is no longer a qualified profile" — cost if wrong: naming only.
- Ruling: revised route => new profile => new cells with a fresh baseline; old cells' learned releases are not migrated (FR-MDL-03).

## Concerns
- Merge: OW2 touches rollout.ts/internal-api.ts/admin.ts; my edits there are localized (rollout.ts: import, BIN_TOKENS, hist read lines; internal-api.ts: solverProvider + startable line + import; admin.ts: PUT /routes + import).
- Deployed DBs with existing cells keyed by profile "production" are orphaned (no migration); their baselines stay but are never served.

## Fix round 1
- I-1 FIXED: `runFixture` (oneshot.ts) throws `solver_unpinned` unless the route's current `provider/model@revision` equals `input.profile.profileId` and `pkg.manifest.profile`; internal-api maps it to 412. Covered by `tests/achl/sweep.test.ts` (revised-route and stale-profile cases; the eval call there now passes the real profile) and `oneshot.test.ts` (fixture calls now pass `routeProfile(...)`). `runSweep` goes through `runFixture`, so it is covered too.
- I-2 FIXED: additive nullable `achl_route.model_id` (db.ts migration); PUT writes the provider model; `qualifiedRoutes` requires `model_id IS NULL OR = providers.model`; a model mismatch counts as a term change on the next PUT (new revision). Test: `final-fixes.test.ts` "I-2".
- Minor done: M-1 (`study_create` now 412 via `solverProvider`; no dedicated test), M-2 (legacy open bin -> 128k bin), M-3 (ponytail note), M-4 (live-loop picks first priced route; traffic error renamed), M-5 + M-6 README clauses, M-6 `localOnly` must be boolean (422) and PUT seeds only while `achlEnabled`.
- Not done: dedicated tests for M-1/M-2/M-6; e2e not run (no docker).
- Commands (in sample-code): `npx vitest run` -> 683 tests, 682 pass, 1 fail (pre-existing `rollout.test.ts > applySafety > isolation violation`, hardcoded NOW clock, OW2 scope); `npx tsc --noEmit` clean; learner pytest -> 81 passed, 13 subtests.
