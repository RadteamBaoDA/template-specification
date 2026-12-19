# ACHL acceptance-criteria map (stub; completed in Task 18)

## Contract driver (Task 15)

Driver: `scripts/achl-contract-driver.mjs` (revision `achlsvc-0.3.0`), run from `rust-lightweight-agent/`:

```powershell
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path ..\sample-code\scripts\achl-contract-driver.mjs)
$env:ACHL_REQUIRE_REAL_DRIVER = "1"; $env:ACHL_EXPECTED_DRIVER_REVISION = "achlsvc-0.3.0"
node --test benchmarks/achl/study.test.mjs benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs benchmarks/achl/routes.test.mjs benchmarks/achl/checks.test.mjs
cargo test --locked --test achl_lifecycle
```

Counts: study 2/2, qualification 3/3, rollout 2/2, routes 3/3, checks 10/10, achl_lifecycle 2/2 tests (16/16 cases), live-qualified 0.

Caveat (owner open point): `achl_lifecycle` 16/16 was run from a `3beae1f~1` archive of `rust-lightweight-agent`, not in-tree. The owner commit `3beae1f` breaks the Rust library compile (`src/adaptive.rs:189`), so `cargo test --locked --test achl_lifecycle` cannot run at HEAD until the owner fixes it. The test file and `tests/fixtures/achl/lifecycle.json` are byte-identical between `3beae1f~1` and HEAD, and the test only spawns the driver.
