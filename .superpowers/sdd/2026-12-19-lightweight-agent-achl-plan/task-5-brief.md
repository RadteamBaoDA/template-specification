### Task 5: Keep tool access stable during MCP refresh

**Files:** Modify src/tools/mod.rs (with_mcp_allowlist, sync_mcp_tools, activate_tools, execute_tool_search), src/harness.rs (attach_mcp and authorization), tests/code_tools.rs.

**Interfaces:** Consume the approved catalog and current permission policy. Produce a capability intersection used for schema display, search, activation and dispatch.

- [ ] **1. Red** Offer a new tool, remove a required tool and replace an approved schema under the same name on a mock MCP refresh. Confirm no stale call reaches the server. Include shell aliases, wildcard grants, resources, hidden delegate_agent and direct invocation of an undiscovered tool.
- [ ] **2. Confirm failure** Run `cargo test --locked --test code_tools achl_capability_ceiling`. Assert a newly discovered forbidden tool remains absent even after a refresh.
- [ ] **3. Implement** Use canonical names and pinned schema identity, deny by default and filter before registration and immediately before execution. Allow tool_search only for approved deferred names. Expose required tools immediately. Fail unsupported_capability on missing required helpers.
- [ ] **4. Verify** Repeat `cargo test --locked --test code_tools achl_capability_ceiling`. Bind permission checks to the actual invocation. Reject unrestricted shell and child execution. Allow approved check/build entrypoints only by host ID. Run the existing deferred MCP test unchanged.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): enforce pinned tool visibility and dispatch`.

