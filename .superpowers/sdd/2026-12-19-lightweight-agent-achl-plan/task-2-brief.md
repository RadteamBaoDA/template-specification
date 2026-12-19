### Task 2: Verify a pinned package before startup

**Files:** Create src/achl.rs and tests/achl_package.rs. Modify src/lib.rs.

**Interfaces:** Consume §4 schema 1 and the independent launcher record. Produce load_launch(assignment: &Path, package: &Path) -> Result<VerifiedLaunch, LaunchError> with private fields and read-only accessors.

- [ ] **1. Red** Accept a valid package. Reject duplicate keys, unknown fields, mismatched digest, changed profile, oversized entry, invalid UTF-8, symlink or junction, traversal, duplicate normalized path and undeclared executable. Change a path after load and assert only the verified in-memory bytes can be used.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_package package_identity`. Call load_launch before the module exists.
- [ ] **3. Implement** Deserialize closed structs with serde and reject duplicate dynamic keys. Hash exact manifest bytes with existing sha2. Check every referenced byte sequence against the independent allowlist, enforce host size limits before allocation and read only from immutable staged storage.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_package package_identity`. Validate disjoint active/deferred names, required checks, catalog references, schema, image, profile, policy, deadline and repair/delegate caps. Return fixed LaunchError codes. No provider call on error.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): validate immutable ACHL launch packages`.

