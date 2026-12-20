# Task 5 report
Status: DONE_WITH_CONCERNS. Files: app/proxy.ts (mod), app/achl/routes-policy.ts, app/achl/model-roles.ts, tests/achl/routes-policy.test.ts (new). No schema change.
Proxy: issue(..., opts?{purpose,studyId,routeRevision}) default purpose run; GrantStore.usage/record/onUsage; usageMeter Transform (bytes forwarded untouched, side line-scan, never throws, missing/malformed => known:false; multi-call aggregate known only if all calls known; totals survive revoke, reset on re-issue); stream_options.include_usage added when stream===true; optional ProxyDeps.policy (absent => unchanged).
enforce: model match, fail-closed if no achl_route row (route_not_qualified), routeRevision binding (route_drift), local_only requires region "local", response_format.type must be in capabilities JSON array.
Tests: full vitest 231 pass (12 files); typecheck clean.
Concerns: (1) TDD RED run not performed - impl written before the first test run (tests then GREEN). (2) Grant has no scope, so enforce uses latest route row per provider_id regardless of scope; roles use scope "default". (3) Capability/region semantics for enforce are my interpretation (spec vague). (4) judgeRoute with no fault returns status ok/eligible (not specified). (5) Meter ignores usage on aborted streams (recorded unknown).

## Fix round 1
Method: tests added first (`describe("fix round 1")` in tests/achl/routes-policy.test.ts), RED captured, then fixes.
RED: `npx vitest run tests/achl/routes-policy.test.ts` -> 8 failed | 18 passed. Excerpts:
- judgeRoute null cost: `expected [ 'ok', 'eligible', [ 'ROUTE_OK' ] ] to deeply equal [ 'blocked', 'held', ... ]`
- grant binding: `expected [Function] to throw an error`; unbound enforce: `expected { ok: true } to match { code: 'route_not_bound' }`
- unqualified route: `expected { ok: true } to match object { ok: false, ... }`; setRole: `expected function to throw an error`
- no-usage dispatch: `expected [] to deeply equal [ false ]`; wiring: server not enforcing (no policy).
Changes: (1) main.ts startServers: `policy: achlPolicy(achlDb)`; achlDb = openAchlDb(dbPath) when achlEnabled else null (-> 403 achl_disabled for achl grants); closed in close(); legacy grants pass. Test drives real startServers + HTTP. (2) Grant/IssueOpts `achl?: {routeRevision: string}`; eval/editor issue throws without it; enforce: no achl -> route_not_bound, achl grant always drift-checked (String(route_revision)). (3) judgeRoute: null cost when not supplied; no-fault null cost -> blocked/held/MISSING_OR_OVERLAPPING_USAGE; table test now passes an explicit cost for non-null faults. (4) forward(): fetch throw / non-ok upstream -> grants.record(grant,{0,0,known:false}) (fires onUsage). (5) enforce denies route_not_qualified unless qualification in {live-qualified, mocked, mocked_ok} (NULL denied; existing enforce test rows now set qualification). (6) setRole throws ApiError(404,"provider_not_found") if providers row missing.
GREEN: `npx vitest run` -> 12 files, 238 passed. `npm.cmd run typecheck` clean.
