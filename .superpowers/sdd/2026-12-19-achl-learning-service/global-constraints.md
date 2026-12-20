## Global Constraints

**Paths, commits and commands**
- All paths are relative to `sample-code/` unless they start with `rust-lightweight-agent/` or `harness2/`. `rust-lightweight-agent/` and `harness2/` are read-only: no edits, no commits.
- Work on branch `feat/achl-learning-service`. Each task ends with a commit step. Commit only after the owner approves (repo CLAUDE.md), with messages `feat(achl): …` / `test(achl): …`.
- Commands are written for PowerShell 7 on Windows, run from `sample-code/` (`npm.cmd` on Windows, `npm` on Linux). Host Python is `py -3.12`.

**Model calls and agent runtime (D-8)**
- The only agent runtime is the Rust client. No OpenCode, Bun, Claude CLI, Codex, gcloud, Vertex or litellm anywhere.
- Every model call goes through `app/proxy.ts`. It uses the endpoint, model and encrypted key of a `providers` row, bound to a grant with a `purpose` of `run`, `eval` or `editor`.

**Privacy and trust**
- [A] AR-1: no prompt, output, path, tool argument, error string or content hash may reach a bucket, the outbox, an `achl_gap` row, feedback counters, the learner, a log line or an editor input. Only numbers, fixed enums and opaque IDs may.
- Trust rules [D] §3: sandboxes and the learner never write releases, catalog items or deployments. The learner never opens SQLite.

**Fixed values from the specs**

| Area | Value |
|---|---|
| Learning triggers (production profile) | 7 complete UTC days (`1 ≤ daysAgo ≤ 7`), ≥ 100 eligible, ≥ 10 failures, `failures*20 ≥ eligible` |
| Learning triggers (`local` profile) | 10 / 3 / 5 %, canary stage minimum 10 minutes and 10 runs per arm |
| Canary stages | 5 → 20 → 50 → 100 %. Each stage needs ≥ 24 h and ≥ 100 completed runs per arm |
| Canary revert and hold | Revert if `stableRate − candidateRate > 0.03`. Hold if `p95Ratio > 1.1`, `tokenRatio > 1.1` or `missingCheckDelta > 0`. Revert at 168 h when a stage is still short |
| Repairs | ≤ 1 per run. Rust launch caps: `delegates = 0`, `maxRepairs ≤ 1` |
| Retention | raw 7 d, aggregate 30 d, decision audit 90 d |
| Bootstrap | ≥ 10 000 replicates, `alpha = 0.05/comparisonsM`, mulberry32 PRNG, ≥ 2 groups per registered domain |
| Rust package limits | Assignment ≤ 256 KiB, manifest ≤ 64 KiB, package ≤ 4 MiB |
| Catalog files | No catalog file with extension exe, bat, cmd, ps1, sh, py, mjs, js, dll, so, dylib, com or vbs. No file starting with `#!` |

**Contract driver**
- Pinned revision: `achlsvc-0.3.0`. It must never start with `mock-`.
- It must answer every case file within the 15 s driver timeout.
- It sees only PATH, Path, SYSTEMROOT, SystemRoot, TEMP, TMP and HOME. Every other path it needs is derived from its own file location.

