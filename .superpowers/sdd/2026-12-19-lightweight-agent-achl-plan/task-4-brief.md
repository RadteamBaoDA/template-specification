### Task 4: Bind the task contract and reviewed workflow

**Files:** Modify src/agent/prompt.rs, src/achl.rs and src/harness.rs. Create tests/achl_prompt.rs.

**Interfaces:** Consume VerifiedLaunch and existing build_system_prompt_sections. Produce trusted_sections(launch: &VerifiedLaunch) -> Result<Vec<String>, LaunchError> using verified bytes.

- [ ] **1. Red** Assert one copy of the task constraints, output contract, required check IDs and source handles survives. Reject extra workflow or lesson, absent trigger, foreign model profile and stale language. A hostile workspace AGENTS.md and skill model override have no effect.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_prompt contract_precedence`. Run with a valid fixture and assert its contract marker is present in the first mock request.
- [ ] **3. Implement** Construct sections in order of host guardrails, mandatory template, selected workflow, optional approved lesson. Keep raw user text in the user role. Resolve skill references without executing scripts or accepting a skill-selected model.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_prompt contract_precedence`. Check a second fresh process has no inherited lesson or plan. Keep all ambient discovery behavior unchanged in the non-ACHL branch.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): assemble immutable workflow and task requirements`.

