### Task 9: Expose bounded measurements without exporting state

**Files:** Modify src/harness.rs and tests/achl_rpc.rs. Create tests/fixtures/achl/measurements.json and tests/achl_projection.rs.

**Interfaces:** Consume HarnessStateSnapshot, UsageTotals and existing tool events at the trusted bridge. Produce a schema-1 projection fixture with exactly the §5 fields. Production projection stays at the BE.

- [ ] **1. Red** Plant a unique marker in paths, state error, tool arguments, stdout and result text. Reject unexpected strings, negative counts, oversized totals and non-finite values. Assert missing usage cannot become a zero-cost win.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_projection projection_boundary`. Assert serializing the raw get_state payload fails the closed schema.
- [ ] **3. Implement** Implement a test-only strict projection oracle. Compare required numeric observables against the mock provider meter. Add a bounded aggregate field to the private profile only if the existing event stream lacks a required count.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_projection projection_boundary`. Check first failure followed by successful repair yields terminal OK and a distinct first-code counter. Keep scope and user routing outside the learning body. Never write raw payloads to test logs.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): enforce numeric-only learning boundary`.

## Milestone B — Independent evaluation adapters

The benchmark files below are test drivers. Reuse the existing Node harness conventions. Each proposed Node test uses node:test, strict assertions and a checked-in expected-result fixture. For platform gates, run the cases against the supplied product test adapter via a subprocess using JSONL on stdin/stdout. Set ACHL_CONTRACT_DRIVER to the absolute path of the locally built test executable. Refuse missing adapters, zero tests or fixture echoes as green evidence. Pin the executable revision. Do not implement a second production decision engine in JavaScript.

