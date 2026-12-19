### Task 8: Separate terminal state from checked output

**Files:** Modify src/cli.rs, src/wss_stream.rs at the terminal forwarding boundary if needed, tests/achl_rpc.rs and tests/support/achl.rs.

**Interfaces:** Consume the existing prompt response and agent_end stream. Produce one primary and at most one authorized repair request using distinct host IDs. The bridge owns snapshot references and the worker owns verdicts.

- [ ] **1. Red** Simulate ack without completion, length stop, max turns, late event from attempt one, interrupted upload and failed scan. A proposed repair fixes one file and breaks another. Assert no verified result and preserve the original.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_rpc checked_terminal`. Assert the test bridge refuses to finalize on acknowledgement alone.
- [ ] **3. Implement** Track the primary until terminal status and matching snapshot receipt. Only the trusted bridge may submit the next prompt with permitted findings. Preserve the original version outside sandbox writes and supply a writable copy. Never replay uncertain external actions.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_rpc checked_terminal`. Recheck all mandatory IDs through the fake worker. Reject missing, repeated or unknown verdicts. Verify successful repair only against the exact second snapshot. Close the child after receipt and ensure no process survives cancellation.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): pin terminal and repair handling across failures`.

