# Task 3 — fix round 1 findings (review base 3d6f2c8, head f2fc931)

## Important
I-1 Seed templates do not produce launchable packages; `tests/achl/packages.test.ts:68-69,109` hard-codes tools instead of `TEMPLATE.toolCeiling`. Real binary: `Unknown built-in tool: read_file` / `run_node_test`. RULING: this task fixes `sample-code/achl-seed/templates.json` toolCeiling (lines ~10,19,28,37,46):
  - jobbench_professional, lab_legal, workbuddy_office, workbuddy_web: `["read","write","edit","grep","find","ls"]`
  - workbuddy_code: `["read","edit","write","grep","find","ls"]` (drop run_node_test; code.tests runs in the checker, not by an agent tool; bash is forbidden in ACHL mode)
  Then add a real-binary acceptance test per seed template: active = toolCeiling, deferred = [], allowedTools = toolCeiling, checks = requiredChecks, built from that family's seed prompt + ONE skill; launch real binary, expect exit 0 with `achlMetrics`. Update any Task 2 test that pins the old names (only templates.json uses them; `web/src/events.test.ts` `write_file` is unrelated — leave it). Note: changing templates.json changes seed catalog/template digests — make sure Task 2 tests still pass.
I-2 `packages.ts:170-174` package dir keyed by manifest digest, but items not named in the manifest (references, extra prompt items) are outside the digest → a second build with the same manifest adds files to a live `data/packages/<digest>/`, and Rust `verify_no_undeclared_or_links` then fails the earlier release with `undeclared_file`. Fix: build into a temp sibling dir and rename into place; if target exists, compare file set + bytes: identical → no-op, mismatch → throw. Test: same manifest + one extra reference item → throw; identical rebuild → no-op.

## Promoted minors (RULING: cheap, correctness)
M-1 `packages.test.ts:14` hard-coded absolute binary path. Resolve `ACHL_RUST_BIN` first, else `join(repoRoot, "rust-lightweight-agent/target/debug/rust-lightweight-agent" + (win32 ? ".exe" : ""))` where repoRoot is found from the test file location; skip with a visible reason when absent.
M-2 `packages.ts:63-65` make `RouteBinding.scopedGrantEnv: "ACHL_GRANT"` and `localOnly` required (Rust skips the grant if scopedGrantEnv omitted → launch without key).
M-4 JSDoc on `PackageInput.items`: exactly one skill and the manifest-named lessons (Rust trusted_named_sections).
