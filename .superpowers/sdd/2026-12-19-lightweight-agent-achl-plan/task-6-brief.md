### Task 6: Reserve model-specific context before every request

**Files:** Modify src/harness.rs (context_breakdown, prepare_next_turn, stream), src/agent/prompt.rs and tests/harness_e2e.rs.

**Interfaces:** Consume model profile, active schemas and pending messages. Produce fit_request against the final provider-bound request, with bounded capacity_exceeded failure.

- [ ] **1. Red** Use Vietnamese multibyte inputs, an enlarged schema after deferred activation, an exactly fitting request and a mandatory contract one token over capacity. Assert mandatory text and unresolved findings survive. Simulate two provider overflow errors.
- [ ] **2. Confirm failure** Run `cargo test --locked --test harness_e2e achl_context_reserve`. Assert the oversized request never reaches the mock provider.
- [ ] **3. Implement** Subtract response, observation and safety reserves using checked arithmetic. Count the final serialized declarations and context, using the profile tokenizer or conservative calibrated bound. Remove optional lessons, examples and unused declarations before compressing old observations.
- [ ] **4. Verify** Repeat `cargo test --locked --test harness_e2e achl_context_reserve`. Recompute after each transformation. Permit one bounded overflow retry. Refuse when mandatory content still cannot fit. Keep existing context inspection fields calibrated for the actual request.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): reserve context for profile-specific tool turns`.

