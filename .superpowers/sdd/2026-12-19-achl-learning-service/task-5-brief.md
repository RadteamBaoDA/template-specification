### Task 5: Model routes, roles, grant purposes and proxy usage meter

**Files:**
- Create: `app/achl/routes-policy.ts`, `app/achl/model-roles.ts`, `tests/achl/routes-policy.test.ts`
- Modify: `app/proxy.ts` (`GrantStore.issue` options, usage meter), `tests/proxy.test.ts`

**Interfaces:**
- Produces, in `proxy.ts`:
  - `GrantStore.issue(runId, sandboxId, providerId, model, expiresAt, opts?: {purpose?: "run"|"eval"|"editor"; studyId?: string})`. The default purpose is `run`.
  - `GrantStore.usage(runId): {input: number; output: number; known: boolean}`.
  - `GrantStore.onUsage?: (g: Grant, u: {input; output; known}) => void`. Budget uses this hook in Task 11.
  - Meter rules:
    - The proxy adds `stream_options: {include_usage: true}` when `stream === true`.
    - It parses `usage.prompt_tokens` and `usage.completion_tokens` from a JSON body, or from the last SSE `data:` chunk that carries `usage`. It still pipes the bytes through unchanged.
    - Missing usage means `known: false` and never counts as zero.
- Produces, in `model-roles.ts`:
  - `setRole(db, role: "editor"|"selector", providerId)` and `roleProvider(db, role): string | null`.
- Produces, in `routes-policy.ts` (single owner of route decisions):
  - `type RouteFault = "route_drift"|"unauthorized_region"|"interrupted_tool_stream"|"quota_error"|"unsupported_format"|"provider_managed_memory"|"usage_overlap"`.
  - `judgeRoute(input: {profile: RouteProfile; fault?: RouteFault; …faultFields}): {status; disposition; reasonCodes: string[]; modelUsed: string; observedCounters: {billedCostUsd: number|null; …}}`. Status, disposition and reason per fault:

    | Fault | Status | Disposition | Reason |
    |---|---|---|---|
    | `route_drift` | failed | rejected | `ROUTE_DRIFT` |
    | `unauthorized_region` | blocked | blocked | `UNAUTHORIZED_REGION` |
    | `interrupted_tool_stream` | failed | failed | `INTERRUPTED_TOOL_STREAM` |
    | `quota_error` | blocked | held | `QUOTA_EXHAUSTED` |
    | `unsupported_format` | blocked | blocked | `UNSUPPORTED_FORMAT` |
    | `provider_managed_memory` | failed | rejected | `PROVIDER_MANAGED_MEMORY` |
    | `usage_overlap` | blocked | held | `MISSING_OR_OVERLAPPING_USAGE` |

    `modelUsed` is always `profile.profileId`. There is never a cross-model fallback.
  - `qualifyCell(profile, workload, probe: RouteProbe): RouteReply`. `RouteProbe.measure()` returns `{ttftMs; p95Ms; availableMemoryMb; tokenBreakdown: {input; output; cached; reasoning}; billedCostUsd; live: boolean}`.
    - `live: false` gives status `mocked`, disposition `mocked_ok` and reason `NO_LIVE_PROBE`.
    - `live: true` with every counter valid gives `live-qualified`.
    - The reply enforces `cached ≤ input` and `cached + reasoning ≤ input`.
  - `enforce(db, grant, requestBody): {ok} | {ok: false; status: 403; code}`. The proxy calls it before forwarding. It checks the model and revision binding, local-only, region, and that the requested format is in `achl_route` capabilities.

- [ ] **Step 1: Write the failing tests.**
  - One `judgeRoute` test per fault (the table above).
  - `usage known from SSE tail`: a scripted provider streams a final chunk with `usage` → `usage(runId)` equals it.
  - `usage unknown when absent`: `known: false`.
  - `editor grant charges editor`: `onUsage` receives `purpose: "editor"`.
  - `qualifyCell refuses cached > input`.
  - All existing proxy tests stay green.
- [ ] **Step 2: Run** `npx vitest run tests/proxy.test.ts tests/achl/routes-policy.test.ts`. Expected: new tests FAIL.
- [ ] **Step 3: Implement.** Meter with a `Transform` that scans complete lines and forwards bytes untouched.
- [ ] **Step 4: Run** the tests. Expected: PASS.
- [ ] **Step 5: Commit** `feat(achl): route policy, model roles, grant purpose and usage meter`.

