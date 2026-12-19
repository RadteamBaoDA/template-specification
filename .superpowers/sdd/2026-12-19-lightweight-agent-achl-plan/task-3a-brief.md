### Task 3a: Bind the selected solver and enforce the provider boundary

**Files:** Modify src/achl.rs, src/cli.rs and tests/support/achl.rs. Create tests/achl_provider.rs and tests/fixtures/achl/routes.json. Inspect src/provider.rs::ApiProtocol and ModelSpec. Map the actual BE proxy adapter and policy owners in the product checkout.

**Interfaces:** Consume VerifiedLaunch and the authorized route binding from T3. Produce validate_profile(launch: &VerifiedLaunch, model: &ModelSpec) -> Result<(), LaunchError> and a synthetic route matrix. Pin provider, model ID, reported revision, gateway deployment, protocol adapter, language, policy and required capabilities. Keep upstream endpoint secrets out of client configuration.

- [ ] **1. Red** Make local, GPT, Claude, GLM and DeepSeek fixture profiles run as primary solvers. Attempt to override the profile via environment, alternate base URL or RPC. Include a local-only job with an unavailable local route. Assert no vendor request or fallback.
- [ ] **2. Confirm failure** Run `cargo test --locked --test achl_provider profile_binding`. The new validator is missing before this step.
- [ ] **3. Implement** Validate the assignment against the authenticated BE route before startup. Expose only the fixed proxy URL, scoped grant and approved model handle. Reject unsupported required features before calling the provider. Keep optional decoding parameters only when supported. Bind provider-managed fields to an explicit deployment revision and conservative token limits.
- [ ] **4. Verify** Repeat `cargo test --locked --test achl_provider profile_binding` and run `cargo test --locked --test provider_resilience`. Check AC-24..26 with mock SSE, including tool ID continuity, fragmented arguments, cancel and throttling. No private reasoning or provider key appears in measurements. Ordinary standalone clients retain both native protocols.
- [ ] **5. Checkpoint** Record supported and blocked capabilities per fixture. After approval commit with `feat(agent): bind approved primary solver profiles`.

