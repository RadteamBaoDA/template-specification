# OW7 report (branch achl/ow7, worktree .worktrees/achl-ow7)

Status: DONE_WITH_CONCERNS. Commits: be3ce33 (merge achl/ow4), then the feature commit (see `git log`).

## Step 0 merge
`scripts/achl-live-loop.ts` conflict resolved keeping OW3's priced-qualified-route lookup (OW4's `soleSolverProvider` no longer exists) plus OW4's `--local`. Blocked message now: "a priced provider with a qualified route (PUT .../routes/<id> with inputUsdPerMtok and outputUsdPerMtok)". OW4's N-9b test needed a `providers` table and the new wording (fixed).

## What changed
- `app/env-models.ts` (new): parse/validate AGENT_MODELS + AGENT_MODEL_<NAME>_* + ACHL_EDITOR_MODEL + ACHL_BUDGET_USD_PER_DAY. Errors name the variable only. apiKey is a non-enumerable property (not in JSON/spread/log).
- `app/config.ts`: loadSettings calls it (fail fast at boot), appends frontier URLs to `allowedBaseUrls`, local URLs to `trustedLocalUrls`; `Settings.envModels?`.
- `app/store.ts`: migration v5 adds `providers.env_managed`; `upsertEnvProvider` (idempotent by name, key re-encrypted with master key; refuses a provider not env-managed), `envManagedNames`.
- `app/achl/admin.ts`: PUT /routes body extracted to exported `applyRoute` (same code path, OW3 revision/bump rules apply); route handler unchanged in behaviour.
- `app/env-seed.ts` (new) + `app/main.ts`: seeding at boot after seedAchl (providers, route qualified+priced, editor role via setRole, budget via setBudget); with ACHL off, providers only. Logs "env model <name> (<kind>) seeded" and a once-per-boot "no longer env-managed" line; no keys or URLs logged.
- `scripts/model-args.ts` (new): `--model <name>` / `--model=` / `--all-models` parsing and selection.
- `scripts/e2e.ts`: `--live-sandbox --model <name>` / `--all-models` -> `runModels`: preflight, then per model an isolated instance seeded with only that model, one chat run on its provider row, cleanup check; prints `PASS|FAIL <name> (<kind>)` + summary; exit 1 on any failure. `--model` without `--live-sandbox` is refused. Default e2e untouched (loadSettings is not even called for the new flags in default mode).
- `scripts/achl-live-loop.ts`: `--model <name>` picks that provider's priced qualified route as solver; unknown name / `--model`+`--local` exit 1; missing model in DB -> `BLOCKED on Q-1`, exit 2.
- `.env.example`, README section 12, `docs/achl-ac-map.md` row.

## Tests
`npx vitest run`: 36 files, 747 tests pass (+32 env-models/seed/args, +1 live-loop, +1 e2e-boundary). `npx tsc --noEmit` clean. Web and learner untouched, not re-run. No e2e, docker, live or model call was made.

## Rulings
- Ruling: local kind requires a private/loopback host for https too (localOnly=1 would otherwise be false) — cost if wrong: a public https self-host endpoint is rejected; use frontier kind or a private address.
- Ruling: private-host check is literal (no DNS), so hostnames other than localhost/host.docker.internal (e.g. gpu.lan) are rejected — cost: use the IP.
- Ruling: `-` in a name maps to `_` in variable names (open-weight -> AGENT_MODEL_OPEN_WEIGHT_*); names colliding after mapping are rejected.
- Ruling: per-model e2e is a live smoke (one run + cleanup), not the scripted Playwright suite, since those scenarios assert scripted-provider output a real model cannot reproduce — cost: less UI coverage per model.
- Ruling: ACHL_BUDGET_USD_PER_DAY sets the existing single learning ceiling (no daily reset exists); re-applied each boot, so a UI change to it is overwritten when the env var is set.

## Concerns
- Budget name says "per day" but the code path is a total ceiling (documented in README).
- Env-managed rows are overwritten from env at each boot (key, URL, model), including UI edits to them.
- `--model` e2e/live-loop untested against a real endpoint by design; the per-model e2e leaves chat-level correctness to whatever the model does with "Create hello.txt".
- achl:live --model needs the same AGENT_MODELS in its shell as the app; it does not verify the editor role equals ACHL_EDITOR_MODEL's provider.

## Fix round 1

Implemented the "Ruling OW7 r1". Commands run: `npx tsc --noEmit` (clean), `npx vitest run` in sample-code: 36 files, 764/764 pass (was 747; +17). No docker, e2e, achl:live or model call.

- I-1 fixed: live `--live-sandbox` settings carry `envModels: undefined` (scripted run never loads AGENT_MODELS). No unit test (inline in `main()`); not covered by a launcher test.
- I-2 fixed: `app/env-seed.ts` seeds route / editor role / budget only when absent or when the env value changed since the last seed (non-secret hash in `achl_meta` keys `env-seed:route:<name>`, `env-seed:editor`, `env-seed:budget`). Role/budget audited (`ROLE_SET`/`BUDGET_SET`), route audit via new `applyRoute(..., actor)` param; actor `env-seed`. Test: admin un-qualify/budget 0/role move survive restart; changed env re-applies. README documents the rule.
- I-3 fixed: `env_file: deploy/.env` (required: false) on `app` and `e2e` in compose; README §12 shows compose commands.
- M-1 fixed (`isNonPublicHost` for frontier). M-2 fixed (stored/allowlisted URL = origin + path, no trailing slash). M-3 fixed (`env_managed = 1` lookup; editor role must equal `ACHL_EDITOR_MODEL` provider else BLOCKED). M-4 fixed (`store.assertEnvNamesFree` in `startServers` before listen, store closed on throw). M-5 fixed (smoke requires proxy-recorded token usage for the run via shared `GrantStore`; writes `reports/e2e-models-<ts>/models.json` with name/kind/status/error only). M-6 fixed (PATCH/DELETE of env-managed -> 409 `env_managed`; `toPublic` not changed). M-7 reworded. M-8 done: renamed `ACHL_BUDGET_USD` (total ceiling), no alias. M-9 fixed (`/^\d+(\.\d+)?$/`, budget cap 1e6). M-10: unknown `--model*`/`--all-model*` flags rejected; isPrivateHost regression forms + isNonPublicHost tests added.
- Not done: test for `startServers` -> `seedEnvModels` wiring (ACHL on/off/emergency) and a launcher test for I-1; live-loop test fixture got an `env_managed` column.
- Concern: the per-model smoke usage check assumes the proxy records usage for the session id (grants issued with runId = session id, `runs.ts`); unverified live.

## Fix round 2
- Merged achl/ow4 (c600b9b) into ow7 (50066b9). Conflicts: `scripts/achl-live-loop.ts` (kept OW4 `pricedRoutes(db, only)`/`buildSteps(..., only)` pin and --local guards; `--model` resolves to the same `pinned` provider id; `--model` + `--local` exit 1), `tests/achl/live-loop.test.ts` (OW4 providers table in N-9b; kept OW7 `--model` test).
- N-1: live-sandbox `loadSettings` gets `AGENT_MODELS: ""`, `achlEnabled: false`, `learnerToken: null`; Playwright env via `playwrightEnv()` (scripts/model-args.ts) strips master key, operator/learner tokens, `AGENT_MODEL_*_API_KEY`; unit test added.
- N-2: README §12 states Compose >= 2.24.0.
- M-3 nit: editor check reads injected `env.ACHL_EDITOR_MODEL`.
- Frontier host: added IPv4-compatible/`::`-prefixed IPv6, NAT64, 6to4, fe80-feff, ff00::/8, `*.localhost`, >=224.0.0.0 (multicast/reserved/broadcast), 198.18/15; tests extended.
- Verify: tsc clean; vitest 37 files / 775 tests pass; checks.test.mjs run (see below).
