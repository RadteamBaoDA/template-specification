# Paired Parity Benchmark Harness (`PLAN-RLA-OCV2-001`)

This directory contains the deterministic loopback behavioral parity harness comparing `rust-lightweight-agent` against pinned OpenCode `v2.4.5`.

> **Scope:** Measures deterministic scripted runtime behavior only. Live model quality, provider cost, and real-world speed require separate paired evaluations.

## Files

- `cases.json` — Frozen 24-case manifest across 6 weighted dimensions (`A`, `T`, `L`, `R`, `S`, `H`; total weight 100), seeds `[713, 714, 715]`, setup bytes, scripts, limits, and SHA-256 hashes.
- `score.py` — Pure stdlib scorer exporting `score(rows, cases)` and `release_status(paired, gates)`.
- `provider.py` — Loopback OpenAI-compatible + MCP + remote resource replay server (zero external network calls).
- `adapters.py` — Isolated workspace runner, capability detection via `--help`, and strict effect-based oracles.
- `run.py` — Paired runner emitting `traces.jsonl`, `details.jsonl`, `manifests.json`, `scorecard.json`, `report.json`, and `report.md`.
- `proof.py` — Hash-bound evidence bundle verifier. `proof.json` seals the run identity and hashes every artifact used by release gates; it detects accidental mixing but is not a producer signature.
- `test_score.py`, `test_run.py` — Unit tests for the scorer, gates, replay server, and runner.

## Frozen Binaries & Manifest

- **Rust control:** commit `7bdbb15f73a348f4ca182d92ba240f2f894cbe2bddb491f430f67fd2088974bd` (`$env:RLA_CONTROL`).
- **OpenCode reference:** `v2.4.5` (`$env:OC_V2`). Older binaries (e.g. `v1.18.27`) are rejected as `INCOMPLETE`.
- **Reviewed Rust control** uses commit `a10f2bd90fb3abfb27376c999f3fcea4249e9ce6cb61f24fa9bf0b2b5d234d1b`.
- The protocol digest covers the case data and all evaluator Python modules except tests. Any change to the fixture, adapter, provider, scoring rules or proof logic requires a fresh capture and all four runs.

## Unit Tests

```powershell
python -B -m unittest discover -s benchmarks/parity -v
```

## Control Baseline & Focused Reruns

Full scoring requires an operator-provided receipt for a disposable VM with
external interfaces disabled, or a network-disabled container that exposes
the fixture provider only on loopback. Bind its `run_id` with `--run-id`.
The receipt records the blocked route probe, active request and tool-call
limits, observed counts, and process-tree cleanup. The runner returns
`INCOMPLETE` without this receipt. Focused runs may omit it for diagnostics
and are never accepted as release evidence.

For a release comparison, use the four-role cohort below. Standalone paired runs
are useful for diagnosis but cannot establish parity against both Rust controls.

Run a focused subset of cases during development (writes `focused_summary.json` and exits `0`):

```powershell
python -B benchmarks/parity/run.py --rust $bin --opencode "$env:OC_V2" --out "$env:TEMP/parity-focus" --cases S2,S4,A3,A4,L4
```

## Full Release Proof (`--proof`)

From `rust-lightweight-agent/` on a clean candidate checkout with Docker and the pinned Office worker image available:

```powershell
$ErrorActionPreference = 'Stop'
$proof = Join-Path $env:TEMP ("rla-proof-" + [guid]::NewGuid())
$env:RLA_SKILL_IMAGE = docker.exe image inspect rust-agent-office:v2 --format '{{.Id}}'
if ($LASTEXITCODE -ne 0 -or $env:RLA_SKILL_IMAGE -notmatch '^sha256:[a-f0-9]{64}$') { throw 'Missing worker image' }
$env:RLA_DOCUMENT_IMAGE = $env:RLA_SKILL_IMAGE
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path
python -B benchmarks/parity/proof.py capture --out $proof --reviewed $env:RLA_REVIEWED_MANIFEST --isolation $env:RLA_ISOLATION_RECEIPT
if ($LASTEXITCODE -eq 2) { throw 'Proof capture incomplete; inspect the reported missing evidence' }
if ($LASTEXITCODE) { throw 'Proof capture failed' }
python -B benchmarks/parity/proof.py verify --proof $proof
if ($LASTEXITCODE) { throw 'Invalid proof bundle' }
```

Capture sets `RLA_RUN_ID`, `RLA_CANDIDATE_SHA256` and a fresh
`RLA_WORKER_RECEIPT` path for the Rust suite. The approved script test writes
the receipt after validating the exact output bytes. Verification checks
the run, binary, pinned image, script, output path, validator and SHA-256.
The same isolation receipt is validated during capture, verification and
cohort preflight. Keep the same worker image available for the cohort.

### Hard Release Gates

`run.py --proof <dir>` requires a valid `proof.json` bundle before evaluating any proof-backed gate. Verify a captured bundle with:

```powershell
python -B benchmarks/parity/proof.py verify --proof "$proof"
```

The manifest binds the run ID, candidate SHA-256, source revision, suite-qualified test identities, both study modes, worker receipt and regression artifacts. The cohort records its own runtime traces after capture. Missing, stale, or changed artifacts yield `INCOMPLETE`; a hash-bound test failure yields `FAIL`. `run.py` then validates all 8 required gates and writes `report.json` and `report.md`:

- `authorization`, `cost`, `mutation_safety`, `recovery`, `artifact_integrity`, `restricted_profiles` — Bound to the sealed proof inventory, candidate SHA-256, and exact named tests passing (`... ok`) in `tests.log`.
- `control_regression` — Requires complete projections against both controls, matched native actions, and no loss of cases, dimensions or total score. A missing or incomplete control invalidates the verdict.
- `suite_completion` — Requires all 13 regression suites and their frozen identities, zero failed/ignored/filtered/zero-test suites, hash-bound worker/trace evidence, plus `parallel.json` and `sequential.json` matching candidate `binary_sha256` with `5/5` on both `baseline` and `adaptive` arms.

Candidate S3 must pass on every seed using the worker image from the proof, even if all controls fail S3. Missing, skipped, stale, or mismatched proof artifacts omit the affected gate and force `INCOMPLETE`.

## Exit Codes

For full parity runs:

- `0` — `PASS` (paired `PASS` and all 8 hard gates `True`)
- `1` — `FAIL` (paired `FAIL` or at least one gate `False`, with no missing gate evidence)
- `2` — `INCOMPLETE` (missing/invalid/stale evidence or incomplete observations)

Focused reruns (`--cases`) exit `0` when all requested case IDs are valid.

## Frozen Four-Role Cohort

After `proof.py capture` and `proof.py verify` pass, run the full release
cohort with the clean role manifests for the original control, reviewed
control, candidate and pinned reference:

```powershell
python -B benchmarks/parity/run.py --cohort `
  --control-manifest $env:RLA_CONTROL_MANIFEST `
  --reviewed-manifest $env:RLA_REVIEWED_MANIFEST `
  --candidate-manifest "$proof/candidate.json" `
  --opencode-manifest $env:OC_V2_MANIFEST `
  --proof $proof --out "$proof/cohort"
```

The cohort evaluates all 24 cases with all three frozen seeds on all four
roles (288 rows). Each Rust role is compared against the same reference rows.
`cohort.json`, `cohort.md`, `cohort-traces.jsonl` and `details.jsonl` retain
the role and seed outcomes; the reports include losses against both Rust
controls and the reference. Focused cohorts and missing proof/manifests return
`2` (`INCOMPLETE`). A complete cohort with a failed release gate or regression
returns `1`; a clean passing cohort returns `0`.
