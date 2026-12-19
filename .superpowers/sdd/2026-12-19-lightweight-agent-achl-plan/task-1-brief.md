### Task 1: Freeze the existing RPC and tool-discovery baseline

**Files:** Create tests/achl_baseline.rs and tests/support/achl.rs. Modify benchmarks/BENCHMARK.md and README.md only for the repeatable invocation. Create docs/plans/achl-implement-state.md to track execution evidence from this first task.

**Interfaces:** Existing run --rpc, get_state, get_context_breakdown and tool_search. Produce spawn_agent_fixture(args: &[&str]) -> RpcFixture in test support.

- [ ] **1. Red** A synthetic task requires ls. Compare default, --tools read,ls and --tools read,ls --defer-tools ls. Assert the deferred arm hides ls before search, activates it on discovery and produces the same expected file listing. Capture an unsuccessful discovery separately.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_baseline baseline_visibility`. Reference the missing spawn_agent_fixture helper first.
- [ ] **3. Implement** Drive the existing binary through piped JSONL in a temporary directory. Stub the provider, isolate HOME and disable MCP, skills and instructions. Leave stdin open through agent_end.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_baseline baseline_visibility`. Record declared schema bytes, reported token estimates, tool errors and terminal outcome by arm. No claim about model accuracy from this scripted trace.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `test(agent): freeze rpc visibility and discovery baseline`.

