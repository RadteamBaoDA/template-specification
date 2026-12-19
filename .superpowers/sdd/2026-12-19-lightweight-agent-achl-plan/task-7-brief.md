### Task 7: Enforce budgets and stop repeated failures

**Files:** Modify src/harness.rs (run_with_loop, follow_up, prepare_next_turn), src/agent/tools.rs, tests/tool_execution.rs and tests/harness_e2e.rs.

**Interfaces:** Consume the immutable remaining grant. Produce per-attempt counts for turns, tools, usage and stop reason. The BE metering proxy remains authoritative across attempts.

- [ ] **1. Red** Race two parallel calls with one tool credit left. Test provider retry at expiry, cancellation during a tool, repeated unchanged invalid actions and a repair after exhausting the original turn budget. No extra side effect or Stop hook continuation is allowed.
- [ ] **2. Confirm failure** Run `cargo test --locked --test harness_e2e --test tool_execution achl_budget_stop`. Observe that a second prompt previously acquired a new per-prompt allowance.
- [ ] **3. Implement** Reserve each tool credit before spawning and a model turn before each call. Share the remaining allowance with retries and repairs. Propagate CancellationToken on deadline. Disable independent Stop continuations for this profile only.
- [ ] **4. Verify** Repeat `cargo test --locked --test harness_e2e --test tool_execution achl_budget_stop`. Stop an exact repeated failed action on unchanged inputs after the second identical failure in this pilot. Keep comparison data only in volatile run memory. Assert changed inputs can proceed under budget.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): bound disposable attempts and repairs`.

