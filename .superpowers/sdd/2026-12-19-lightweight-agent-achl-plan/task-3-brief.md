### Task 3: Restrict launch and command dispatch

**Files:** Modify src/cli.rs (parse_run, execute, run_stdin_rpc), src/harness.rs (HarnessConfig, Harness::new, prompt). Create tests/achl_rpc.rs.

**Interfaces:** Consume VerifiedLaunch. Add HarnessConfig.achl: Option<Arc<VerifiedLaunch>> default None and run --rpc --achl-assignment <FILE> --achl-package <DIR>. Reuse existing RpcCommand and parse_rpc_command from src/wss_stream.rs.

- [ ] **1. Red** Require both flags only on run --rpc. Assert set_model, permission edits, load_session, steering, continuation, untrusted slash expansion, duplicate prompt IDs and queued prompts during pending MCP are denied. Abort and state inspection still work. Test vanilla RPC unchanged.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_rpc restricted_commands`. The valid launch initially reports unknown options.
- [ ] **3. Implement** Parse only in parse_run. Bind before provider initialization. Reject conflicting flags and environment overrides. Select the fixed host route and an isolated agent directory. Disable session persistence, ambient hooks, implicit trust, bypass, project instructions and unapproved MCP discovery.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_rpc restricted_commands`. Before enqueue, allow only prompt, get_state, get_context_breakdown and abort. Enforce one outstanding prompt through terminal delivery, including parked MCP requests. Treat user task strings as literal data. End through controlled EOF after terminal receipt.
- [ ] **5. Checkpoint** Record evidence and review the diff. After approval commit only this task’s files with `feat(agent): restrict disposable stdio launch and commands`.

