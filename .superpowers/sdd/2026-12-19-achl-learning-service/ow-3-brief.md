# OW3 — pinned solver cell identity + finer p95 + route semantics (owner point 5, N-5). Worktree `.worktrees/achl-ow3`, branch `achl/ow3`.

File scope: `sample-code/app/achl/{releases,cells,seed*,sweep,triggers,model-roles,metrics/buckets*}.ts` (whatever owns
cell keys, ACHL_PROFILE and token histograms — find them), the `PUT /routes/:providerId` handler in `admin.ts` ONLY
(OW2 edits other admin.ts handlers), the study-solver lookup (`soleSolverProvider`), their tests. Do not edit rollout.ts
gate logic (OW2) except the p95 helper if it lives there — coordinate by keeping your change to the histogram/p95 function.

Spec: §5 table "solver of a study is the cell's pinned profile"; §465 "profile is provider ID, model ID and route revision".
Read progress.md lines with "Ruling I-5", "ACHL_PROFILE", "p95" for history.

1. Cell identity carries the pinned profile: profile = `<providerId>/<modelId>@<routeRevision>` of a qualified
   `achl_route` (latest revision). Replace the constant `ACHL_PROFILE="production"` in cell keys. Seeding/registration
   creates cells per qualified profile; with no qualified route, nothing is seeded for learning (user runs still work, no
   ACHL cell → no learning, reported, not an error). A study's solver = its cell's profile (no more "sole qualified
   provider"/412 `solver_unpinned` heuristic; a cell whose route is un-qualified or revised gets no new studies and
   falls back to its baseline per FR-MDL-03). Keep `RouteBinding.profileId`/manifest.profile consistent with the Rust
   side contract (`route.profile_id == manifest.profile`) — check `rust-lightweight-agent` reads (read-only) so packages
   still load. User runs map to the cell of the route they actually used.
2. N-5: `PUT /routes/:providerId` — (a) multiple qualified providers are now allowed (each has its own cells), so drop
   the single-solver assumption everywhere instead of 409; (b) omitted fields merge with the stored row; (c) bump
   `route_revision` when capabilities/region/localOnly/price change (pure qualification toggle edits in place);
   (d) invalid prices → 422 even when `qualified:false`; cap `capabilities` length at 32.
3. Finer p95 (owner point 5b): token histogram bins become geometric with factor 1.05 from 64 tokens up to 256k
   (resolution < the 1.1 p95 gate). Keep bucket storage AR-1 clean (counts only). Old bins in existing rows: treat as
   coarse (map to bin upper bound) — no migration required beyond that. Test: candidate p95 1.12× stable → gate fires;
   1.05× → does not.
Update affected tests, seeds, scripts (`achl-sweep.ts`, `achl-live-loop.ts` solver lookup), README notes. Run vitest +
tsc + learner pytest + contract suites (vitest contract.test.ts).
