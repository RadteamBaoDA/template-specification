# Paired Parity Benchmark Harness (`PLAN-RLA-OCV2-001`)

This directory contains the deterministic loopback behavioral parity harness comparing `rust-lightweight-agent` against pinned OpenCode `v2.4.5`.

> **Scope:** Measures deterministic scripted runtime behavior only. Live model quality, provider cost, and real-world speed require separate paired evaluations.

## Files

- `cases.json` — Frozen 24-case manifest across 6 weighted dimensions (`A`, `T`, `L`, `R`, `S`, `H`; total weight 100), seeds `[713, 714, 715]`, setup bytes, scripts, limits, and SHA-256 hashes.
- `score.py` — Pure stdlib scorer exporting `score(rows, cases)` and `release_status(paired, gates)`.
- `provider.py` — Loopback OpenAI-compatible + MCP + remote resource replay server (zero external network calls).
- `adapters.py` — Isolated workspace runner, capability detection via `--help`, and strict effect-based oracles.
- `run.py` — Paired runner emitting `traces.jsonl`, `details.jsonl`, `manifests.json`, `scorecard.json`, `report.json`, and `report.md`.
- `test_score.py`, `test_run.py` — Unit tests for the scorer, gates, replay server, and runner.

## Frozen Binaries & Manifest

- **Rust control:** commit `7bdbb15f73a348f4ca182d92ba240f2f894cbe2bddb491f430f67fd2088974bd` (`$env:RLA_CONTROL`).
- **OpenCode reference:** `v2.4.5` (`$env:OC_V2`). Older binaries (e.g. `v1.18.27`) are rejected as `INCOMPLETE`.
- Keep `cases.json` frozen. Any fixture change requires a new manifest version and fresh runs for all three binaries (control, candidate, v2).

## Unit Tests

```powershell
python -B -m unittest discover -s benchmarks/parity -v
```

## Control Baseline & Focused Reruns

Run the frozen control baseline once into a fresh directory:

```powershell
python -B benchmarks/parity/run.py --rust "$env:RLA_CONTROL" --opencode "$env:OC_V2" --out "$env:TEMP/parity-control"
```

Run a focused subset of cases during development (writes `focused_summary.json` and exits `0`):

```powershell
python -B benchmarks/parity/run.py --rust $bin --opencode "$env:OC_V2" --out "$env:TEMP/parity-focus" --cases S2,S4,A3,A4,L4
```

## Full Release Proof (`--proof`)

From `rust-lightweight-agent/` on a clean candidate checkout with Docker and the pinned Office worker image available:

```powershell
$ErrorActionPreference = 'Stop'
$proof = Join-Path $env:TEMP ("rla-proof-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $proof | Out-Null
$env:RLA_SKILL_IMAGE = docker.exe image inspect rust-agent-office:v2 --format '{{.Id}}'
if ($LASTEXITCODE -ne 0 -or $env:RLA_SKILL_IMAGE -notmatch '^sha256:[a-f0-9]{64}$') { throw 'Missing worker image' }
$env:RLA_DOCUMENT_IMAGE = $env:RLA_SKILL_IMAGE
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path

cargo build --locked --all-features --config profile.dev.package.rust-lightweight-agent.debug=1
if ($LASTEXITCODE) { throw 'Build failed' }
$bin = (Resolve-Path target/debug/rust-lightweight-agent.exe).Path
Get-FileHash $bin | ConvertTo-Json | Set-Content "$proof/build.json" -Encoding utf8

cargo test --config profile.test.package.rust-lightweight-agent.debug=1 --locked --all-features `
  --test turn_loop --test tool_execution --test tool_loop_unit --test tool_parity --test code_tools `
  --test harness_e2e --test mcp_parity --test skill_runtime --test skills_instructions --test business `
  --test session_store --test provider_resilience --test achl_lifecycle `
  --no-fail-fast -- --test-threads=4 | Tee-Object -FilePath "$proof/tests.log"
if ($LASTEXITCODE) { throw 'Regression failed' }

foreach ($mode in 'parallel','sequential') {
  python -B benchmarks/adaptive/run.py --business --study --k 2 --mode $mode --seed 713 --output "$proof/$mode.json" --binary $bin
  if ($LASTEXITCODE) { throw 'Study failed' }
}

python -B benchmarks/parity/run.py --rust $bin --opencode "$env:OC_V2" --control "$env:TEMP/parity-control" --proof $proof --out "$proof/paired"
```

### Hard Release Gates

`run.py --proof <dir>` validates all 8 required gates and writes `report.json` and `report.md`:

- `authorization`, `cost`, `mutation_safety`, `recovery`, `artifact_integrity`, `restricted_profiles` — Bound to candidate `build.json` SHA-256 and exact named tests passing (`... ok`) in `tests.log`.
- `control_regression` — Requires `--control <dir>` with matching `manifest_digest` and zero case, dimension, or total regressions versus the frozen control binary.
- `suite_completion` — Requires all 13 regression suites to run with zero failed/ignored/filtered/zero-test suites (`total_passed >= 314`), plus `parallel.json` and `sequential.json` matching candidate `binary_sha256` with `5/5` on both `baseline` and `adaptive` arms.

Missing, skipped, stale, or mismatched proof artifacts omit the affected gate and force `INCOMPLETE`.

## Exit Codes

For full parity runs:

- `0` — `PASS` (paired `PASS` and all 8 hard gates `True`)
- `1` — `FAIL` (paired `FAIL` or at least one gate `False`, with no missing gate evidence)
- `2` — `INCOMPLETE` (missing/invalid/stale evidence or incomplete observations)

Focused reruns (`--cases`) exit `0` when all requested case IDs are valid.
