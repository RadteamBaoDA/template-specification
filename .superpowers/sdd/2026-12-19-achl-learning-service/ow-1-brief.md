# OW1 — check integrity + PDF bomb cap (owner points 2, 3). Worktree `.worktrees/achl-ow1`, branch `achl/ow1`.

File scope: `rust-lightweight-agent/benchmarks/achl/checks.mjs` (+ its node tests in that benchmarks dir),
`rust-lightweight-agent/src/tools/documents.rs`, `sample-code/deploy/checker/*` (run-checks.mjs, checks-runner.mjs),
`sample-code/app/achl/checker.ts`, `sample-code/tests/achl/checker.test.ts`, `sample-code/deploy/Dockerfile.checker`.
Do NOT edit `rust-lightweight-agent/src/adaptive.rs` or any other Rust file. Do NOT run docker (OW4 owns docker).

## Point 2 — `pdf_extract` decompression bomb (security MEDIUM)
`rust-lightweight-agent/src/tools/documents.rs` `pdf_extract` has no cap on decompressed size. Cap it the same way the
xlsx path is capped (find the existing 32 MiB-style limit in that file and reuse the constant/pattern): stop and return a
clear error once summed decompressed stream bytes or extracted text exceed the cap. Add a unit test with a small
crafted PDF whose stream inflates past a test-lowered cap (or a test-only cap parameter) → error, no OOM.
Build note: branch base 3beae1f does not compile (`src/adaptive.rs:189`, owner's in-progress work fixes it uncommitted
on main). Verify in a scratch overlay: copy `D:/Project/AIProject/template-specification/rust-lightweight-agent`
(working tree, excluding `target/`) to your scratch dir, overlay your `documents.rs`, run
`cargo test --lib tools::documents` (and `cargo check --all-targets`) there. Commit only `documents.rs` on your branch.

## Point 3 — pinned `checks.mjs` holes (security)
Read the ledger line in progress.md mentioning "OPEN POINT (owner, security — pinned checks" for the repro notes.
(a) `code.tests` forged pass: a snapshot module calling `process.exit(0)` at import makes node --test report
   `# tests 1 / # pass 1`. Fix: parse the TAP; every test FILE must report ≥1 nested subtest that passed, and the
   total passing nested subtests must be ≥ the check's `minTests` (new optional field, default 1). A file whose only
   result is the file-level entry = fail with a distinct code. Regression test: snapshot with `process.exit(0)` at import
   → fail; normal suite → pass.
(b) `web.action` vm escape via outer-realm objects (e.g. `document.getElementById.constructor("return process")()`
   → print `{"ok":true}`). Fix the root cause: no outer-realm object may be reachable from the page context. Build the
   DOM/shim inside the vm context (evaluate its source string in the context) and pass only primitives (strings/numbers)
   across the boundary; the verdict is computed outside from primitives. Defense in depth: run the web.action evaluation
   in a child `node` with the permission model (`--permission`, no `--allow-child-process`, no `--allow-worker`, no fs
   write) and a timeout. Regression tests for: constructor chain on DOM methods, `this.constructor.constructor`,
   `Error.prepareStackTrace`, `arguments.callee.caller`, `__proto__` walk — each must NOT yield `process` / a pass.
(c) Code-executing checks (`code.tests`, `web.action`) must run last: enforce the ordering in the check runner (sort,
   not convention) so a detached grandchild cannot mutate `/check/out` before non-executing checks read it; test it.
Keep the checks' JSON output contract unchanged (other code parses it). Run the benchmark node tests in
`rust-lightweight-agent/benchmarks` (node --test) and `sample-code` vitest (contract.test.ts spawns them).
