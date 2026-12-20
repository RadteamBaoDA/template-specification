# WP-4 review — boot lifecycle, one-shot, UI, scripts, learner

Scope: `a8d831b..cb55aaf` on `achl/wp4` (worktree `.worktrees/achl-wp4`), against `code-defects-triage.md` §WP-4 (B19–B29) and `wp-4-report.md`. Read-only review. Suites not re-run. Two Node probes run in the scratchpad (see Probes).

## Spec compliance: PASS (11/11)

| Item | Verdict | Note |
|---|---|---|
| B19 | ✅ | `openAchlDb` body wrapped and `db.close()` called before rethrow. The test (a VIEW named `achl_route`, then a spy on `close`) fails without the fix (0 calls). |
| B20 | ✅ | ACHL-on seeds (`seedAchl` → `seedEnvModels(store, achlDb)` → `seedBaselineReleases` → slot reset) now run before `createApp`/listen. The catch closes servers, `lifecycle?.dispose()`, the timers, `achlDb?.close()` and `store.close()`, then rethrows `e`. No double close: a throw inside `openAchlDb` leaves `achlDb` null, and B19 closes that handle. No cleanup step can throw, so the original error survives. OW7 order is unchanged: models are seeded after `seedAchl` with ACHL on, and providers only (`seedEnvModels(store, null)`) with ACHL off or a persisted emergency. The test fails without the fix (the seed threw after `listen`). |
| B21 | ✅ | Decodes first (binary → `omitted++`, then continue). Over the cap → `omitted++`, then continue. The test fails without the fix (`{}` / 0). |
| B22 | ✅ | `disposeCancel` is kept and called in `shutdown()`. The prototype spy is resolved at call time, so the test fails without the fix. |
| B23 | ✅ | An `exit` handler rejects (a no-op once settled). The bad-path test would hang without the fix. |
| B24 | ✅ | `PublicProvider.envManaged` comes from `row.env_managed === 1`. Every `toPublic` caller reads `SELECT *`. No key is exposed. The server still answers 409 `env_managed`. The UI hides Edit/Delete and shows "Managed by AGENT_MODELS". |
| B25 | ✅ | `probeAchl` keeps the error code. `achlOffNotice` says "disabled" only for `achl_disabled`. Web tests cover 401, 503 and 200. |
| B26 | ✅ | `answers(port, host)` is called with `settings.proxyHost`. A probe on this Windows host shows that 127.0.0.2 binds and the old 127.0.0.1 check is refused, so the test is **not** vacuous here (or on Linux). It would return early only on hosts such as macOS. |
| B27 | ✅ | Step 9 is renamed, and the `docs/achl-ac-map.md` row matches. |
| B28 | ✅ | `_shape_ok` checks the containers (policy/internal dict, history a list of dicts) and the numeric `retryLimit`/`retryCount`, and holds with `INVALID_INPUT` and `policyValid: False`. The `{"policy": "x"}` test fails without the fix (AttributeError). |
| B29 | ✅ | `elif not status`. The test covers `""`. |

Constraints: AR-1 holds (no new logging; the notice shows only server enum codes). Env-managed rows stay read-only (409, unchanged). The API exposes no key. Boot fails closed and releases ports and handles. No new dependencies.

Out-of-list change `tests/providers.test.ts` (`envManaged: false`): **accepted**. B24 forces it, because that test asserts the exact response shape.

## Findings

| # | Severity | Finding |
|---|---|---|
| M1 | Minor (test) | No test reaches the B20 catch's server-close loop or `store.close()`. The tested throw (`seedBaselineReleases`) now happens before any listen, so `servers` is empty, and deleting the loop would fail no test. The test title also says it "closes the store", which it never asserts. Add a case that throws after the mgmt listen (e.g. a providers-only `seedEnvModels` failure with ACHL off). |
| M2 | Minor (test) | B21's over-cap `continue` branch is untested: `a.bin` is binary, so it takes the decode branch. Reverting only the cap `continue` to `break` would still pass. Add a >1 MiB text file followed by a small text file. |
| N1 | Nit | `web/src/api.ts` `Provider` has no `envManaged`, and `Providers.tsx` casts locally. Add `envManaged: boolean` to the shared type (one line) and drop the cast. This is acceptable for now because the runtime is correct. |
| N2 | Nit | The new `Providers.tsx` map block is not prettier-formatted (indentation inside the callback). |
| N3 | Nit | The B20 catch does not undo the OneShot `onCancel` hook or the `wireGrantUsage` listener on the caller's `GrantStore` when a later step throws (`seedEnvModels(null)` under a persisted emergency, `createProxy`, `createInternalApi`). This is harmless in a dying process (`slotRun` is null) and matters only for in-process callers (tests, sweep). |
| N4 | Nit | The comment "Seeds run before anything listens" holds only for the ACHL-on seeds. The providers-only `seedEnvModels(store, null)` still runs after the mgmt listen. The catch covers it and the OW7 order is right, but it could move above `createApp` to match the comment. |
| N5 | Nit | Some malformed input still raises in B28 (outside the triage's list): `inp` that is not a dict; `devGroups`/`holdoutGroups`/`allowedFallbackReasons` that are not iterable or not hashable; `retryCount`/`retryLimit` of `inf`/`nan` (Python `json` accepts `Infinity`/`NaN`, and `int()` raises on them). The docstring's "never a crash" claim is too strong. |
| N6 | Nit | The B26 test passes silently where 127.0.0.2 cannot bind. Use `ctx.skip()` so a skip shows as a skip. |
| N7 | Nit | The B27 test is a source-string match. `buildSteps` is exported, so asserting `steps[8].name` would test behaviour. |
| N8 | Nit | Two WP-4 file-list items were dropped without saying so. (a) The `web/e2e/achl.spec.ts:5` header comment (T17 R1-N1: "runs only the ACHL-off read-only test") was not reworded, and the report does not mention it. (b) The report says it found "no specific stale figure", but triage line 45 names `docs/achl-ac-map.md:52,99` (685/719). Leaving those lines is defensible because they are dated run records, but the report should say so. |

## Probes (scratchpad `wp4/`)

- `closeprobe.mjs`: `http.Server.listen(port, "127.0.0.1")` followed at once by `close()` (before the deferred bind) never binds, and the port can be bound again. So the B20 catch releases a listener even when it is still pending.
- `hostprobe.mjs`: on this host, binding 127.0.0.2 works and a connect to 127.0.0.1 is refused (so B26 is not vacuous). For `0.0.0.0` and `::`, connecting to the same host succeeds, so the new check does not regress the wildcard binds.

## Verdict

**Approved.** All 11 items match the triage, and every fix has a test that fails without it. The findings are Minor test gaps and nits, so a follow-up can take them. None blocks the merge.
