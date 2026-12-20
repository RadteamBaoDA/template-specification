# Task 3 report: package and assignment builder accepted by Rust `load_launch`

Status: DONE_WITH_CONCERNS
Commit: f2fc931 on branch achl/t3 (base 3d6f2c8), files `sample-code/app/achl/packages.ts` and `sample-code/tests/achl/packages.test.ts`.

## Implementation

`sample-code/app/achl/packages.ts` exports:
- `buildPackage(dataDir, input)`: writes `<dataDir>/packages/<digest>/manifest.json` and `items/<sha256>.md` for each item. `digest` is the sha256 of the exact manifest bytes. Rebuilds are byte-identical.
- `buildAssignment(input)`: returns camelCase JSON with `schema: 1` and `maxPackageBytes: 4194304`. It throws above 256 KiB.
- Types: `CatalogEntry`, `PackageManifest`, `TaskContract`, `RouteBinding`, `PackageItem`, `PackageInput`, `AssignmentInput`.

Rejects, as the brief lists:
- Item ids with a forbidden extension (exe, bat, cmd, ps1, sh, py, mjs, js, dll, so, dylib, com, vbs).
- Item text starting with `#!`.
- Duplicate item ids, and duplicate item content (two items with identical text would share one `items/<sha>.md` path, which Rust rejects).
- Overlap between `active` and `deferred`.
- Manifest above 64 KiB, and package above 4 MiB.

Field names were checked against `rust-lightweight-agent/src/achl.rs` (`AssignmentRecord`, `CatalogEntry`, `TaskContract`, `RouteBinding`, `ManifestLimits`, all with `deny_unknown_fields`) and against `validate_profile` and the CLI launch path in `src/cli.rs`. The assignment and manifest use only the fields Rust defines.

## Tests

`sample-code/tests/achl/packages.test.ts` has 7 tests. Seed fragments are read from `achl-seed/catalog` by the sha256 that `seedAchl` recorded in `achl_catalog_item`.

Rust binary: `ACHL_RUST_BIN` if set, otherwise the main checkout's `rust-lightweight-agent/target/debug/rust-lightweight-agent.exe`. The binary exists, so the Rust tests ran and were not skipped (verified with `--reporter=verbose`).

## RED

1. Before the implementation existed, the suite failed to load:
   `Error: Cannot find module '../../app/achl/packages.js'`, `Tests no tests`.
2. After implementing `packages.ts`, the Rust launch test failed:
   `expected 1 to be +0`. Running the binary by hand gave `harness init failed: Unknown built-in tool: read_file`. Rust accepted the package and assignment, and then rejected the tool names.
3. With the tool names changed to `read`/`write`, one overlap test failed. Its fixture used `deferred: ["read_file"]`, so it did not overlap `active: ["read"]`. I fixed the fixture to `deferred: ["read"]`.

## GREEN

Commands run in `sample-code/`:

- `npx vitest run tests/achl/packages.test.ts --reporter=verbose`: 7 passed, 0 skipped.
  - digest is sha256 of manifest bytes and rebuild is byte-identical
  - rejects .py, .mjs and shebang items
  - rejects active and deferred tools that overlap
  - manifest checks cover contract.requiredChecks
  - emits camelCase schema-1 JSON within the 256 KiB limit
  - Rust load_launch accepts the package (exit 0, `achlMetrics` in stdout, no launch error codes on stderr)
  - Rust rejects a tampered item (non-zero exit, stderr contains `digest_mismatch`)
- `npx vitest run` (full suite): 15 files, 285 tests passed.
- `npm run typecheck`: exit 0, no errors.
- `npm.cmd ci` was run once to install dependencies (exit 0).

## Deviations and concerns

1. **Seed templates use tool names Rust does not know.** `achl-seed/templates.json` `toolCeiling` lists `read_file` and `write_file`. Rust's built-in tools are `read` and `write` (`src/tools/mod.rs`), so a real launch with the seed tool ceiling fails with `Unknown built-in tool: read_file`. The test uses `read`/`write`. The seed data is Task 2 territory, so I did not change it. It needs fixing before a real launch. Affected: every template in `templates.json`.
2. **Not checked at build time** (Rust checks them at launch): `active`/`deferred` ⊆ `allowedTools`; `promptId`/`skillId` exist with kinds `prompt`/`skill`; `checks` ⊇ `contract.requiredChecks`. The brief said not to reimplement Rust validation beyond the listed rejects. The "checks ⊇ requiredChecks" test checks only the seed template's own requiredChecks against the manifest. `buildPackage` does not receive the contract, so it cannot enforce this itself.
3. **Item extension check applies to the item id.** Items are always written as `.md`, so a forbidden extension can only come from the id. I read "rejects .py, .mjs … items" as applying to the id. If the brief meant something else, this needs a change.
4. **Rust test binary path.** The fallback is the main checkout's binary, as the brief directs. It is built from the main checkout's source, which may not match this worktree's `rust-lightweight-agent/` source. I did not rebuild it.
5. **Report location.** The brief's path is under `.worktrees/achl/.superpowers/...`. That is a different worktree from my own (`achl-t3`). I wrote the report to the path the brief gave.

## Fix round 1
- I-1: `achl-seed/templates.json` toolCeiling → `read,write,edit,grep,find,ls` (workbuddy_code: `read,edit,write,grep,find,ls`, run_node_test dropped). Tests: new `seed templates launch with the real binary` (5 templates; active=toolCeiling, deferred=[], allowedTools=toolCeiling, checks=requiredChecks, seed prompt + one skill) — RED before (`Unknown built-in tool: read_file`), GREEN after; all 5 RAN (not skipped; verbose run shows no skipped).
- I-2: `buildPackage` builds into `packages/.tmp-*` then renames; existing dir → file-set + byte compare, identical = no-op, else throws. Test: same manifest + extra reference throws, identical rebuild no-op, live dir untouched (RED before: did not throw).
- M-1: binary = `ACHL_RUST_BIN`, else walk up from test file to find built `rust-lightweight-agent/target/debug/...` (worktree falls through to main checkout); console.warn when skipped.
- M-2: `RouteBinding.localOnly` and `scopedGrantEnv` required. M-4: JSDoc on `PackageInput.items`.
- Commands: `npx vitest run` → 15 files, 291 passed; `npm run typecheck` clean.
