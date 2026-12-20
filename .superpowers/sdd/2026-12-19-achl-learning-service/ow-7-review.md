# OW7 review: env-seeded models (frontier/local) and per-model e2e / live-loop entry points

Scope: `be3ce33..06d21cf` (OW7's own commit) in worktree `.worktrees/achl-ow7`, against `ow-common.md` and `ow-7-brief.md`.
Read-only review. I ran no e2e, docker or model call. I ran `npx vitest run tests/env-models.test.ts tests/achl/live-loop.test.ts`: 38/38 pass.
I also ran an offline probe of `parseEnvModels` with crafted URLs, prices and budgets (results below).

## Verdicts

- **Spec compliance: ✅** (with one partial). The env format, kind rules, fail-fast validation that names only the variable, the idempotent upsert through `ProviderStore` (key encrypted with the master key), the route seeding through the shared `applyRoute` (so the OW3 revision/bump rules apply), the env-managed flag with refusal of a UI-created provider, the "no longer env-managed" log line, the `--model` / `--all-models` / `achl:live --model` entry points, and the docs are all present.
  - Partial: the editor role and the budget go through `setRole` / `setBudget` directly, not through the HTTP handlers' path. So the `ROLE_SET` / `BUDGET_SET` audit rows that `PUT /roles` and `PUT /budget` write are skipped (see I-2).
- **Quality: ❌.** There are no Critical findings, but three Important ones:
  - the existing `--live-sandbox` mode silently picks up the env models;
  - every boot silently overwrites admin actions on qualification, budget and role, without audit;
  - the documented compose path never passes the model variables, so per-model e2e is not ready to run as documented.

Counts: **Critical 0 · Important 3 · Minor 10 · Cannot-verify 4**

## Security focus: what was checked and holds

1. **Secrets.**
   - The key is non-enumerable on `EnvModel`. It does not appear in `JSON.stringify`, spreads, `util.inspect` (default) or `structuredClone` (probe confirmed).
   - It is encrypted with the master key through the same `encrypt` (AES-256-GCM, AAD = id + baseUrl) as UI providers. The test checks that the ciphertext column does not contain the plaintext.
   - Seed logs carry names and kinds only. All `parseEnvModels` errors name the variable and never a value. This includes a URL with userinfo, and a key containing whitespace or NBSP.
   - The `runModelSmoke` failure text is a status or code, or an `Error.message` from fetch, preflight or the store. None of these contain a key.
   - `toPublic` exposes only `hasKey`.
2. **Allowlist and SSRF.** `isBaseUrlAllowed` is an exact string match (`config.ts:90`). Env adds only the exact validated URL; nothing is prefix- or host-wide. Local-kind probe results:
   - Rejected: `0.0.0.0`, `169.254.169.254`, `[::ffff:127.0.0.1]`, `[::ffff:a9fe:a9fe]`, `fe80::1`, `fc00::1`, `100.64.0.1`, `localhost.`, `host.docker.internal.evil.example`, `http://127.0.0.1@evil.example`, `http://evil.example#@127.0.0.1`.
   - Accepted, and every one of these really is loopback or private after WHATWG normalisation: decimal `2130706433`, octal `0177.0.0.1`, trailing dot `127.0.0.1.`, `[0:0:0:0:0:0:0:1]`, `127.0.0.1\@evil` (host is 127.0.0.1).
   - The proxy re-parses with the same WHATWG parser (`proxy.ts:267`, string concat then `fetch`), so validation and use agree today (see M-2 for hardening).
3. **Runtime reads come from the DB.**
   - There are no `AGENT_MODEL*` / `ACHL_EDITOR_MODEL` / `ACHL_BUDGET*` reads in any request path.
   - The proxy uses `store.resolve(row)`. `achl:live --model` and the per-model smoke look up the provider row by name in the DB.
   - The URL allowlist itself is still env-derived. That is pre-existing by design.
4. **Isolation and fallback.**
   - Each per-model smoke runs on a fresh temp DB and a fresh master key with `AGENT_MODELS=<that one>`, so other models' keys are never loaded.
   - The scripted provider is never started on the `--model` path.
   - `--model` without `--live-sandbox` is refused (exit 1). An unknown model is refused before preflight.
   - `achl:live`: an argument error exits 1, and a missing model or precondition is `BLOCKED on Q-1`, exit 2.

## Important

### I-1 Existing `--live-sandbox` (no `--model`) mode now seeds the env models into the scripted live e2e instance
`scripts/e2e.ts:223-232`: the live branch spreads `loadSettings({...process.env, …})` and overrides only the two URL lists, so `settings.envModels` survives. Then `startServers` calls `seedEnvModels` (`app/main.ts:220` / `:263`). With `AGENT_MODELS` in the environment:
- the live scripted run's DB gets the real providers, with their real keys encrypted under the per-run key;
- the provider list Playwright sees changes;
- with `ACHL_ENABLED=1`, env routes are qualified/priced and the editor role and budget are set in that instance;
- an invalid `AGENT_MODELS` now aborts the existing live e2e.

The report's claim "default e2e untouched" is true only for the no-flag mode.

**Fix:** in the live branch, add `envModels: undefined` next to `allowedBaseUrls` / `trustedLocalUrls`, or pass `AGENT_MODELS: ""` in that `loadSettings` env. Add a unit test that the live-mode settings carry no `envModels`, or a launcher test with `AGENT_MODELS` set to an invalid value plus `--live-sandbox` that does not fail with an `AGENT_MODEL_*` error.

### I-2 Every boot re-applies qualification, region/localOnly, price, editor role and budget, silently undoing admin actions, and role/budget are unaudited
`app/env-seed.ts:19,23,24`:
- `applyRoute(..., { qualified: true, localOnly, region, prices })`, `setRole` and `setBudget` run on every boot.
- So an admin who un-qualifies a route or lowers the budget to 0 to stop spend gets paid work re-enabled by a restart.
- A UI region or price edit flips back, and each flip opens a new route revision with fresh cells.
- `setRole` / `setBudget` are called without the `audit(... ROLE_SET / BUDGET_SET)` that `PUT /roles` / `PUT /budget` write (`admin.ts` `/roles/:role`, `/budget`).
- The route audit row says `actor: "admin"` (`admin.ts:119`), though no admin acted.

This conflicts with the owner rule "env only seeds the DB" and with FR-LRN-06 (explicit budget ceiling; no unbudgeted inference).

**Fix (smallest):**
- Seed role and budget only when absent: `if (!roleProvider(db,"editor"))`, and no `achl_budget` row for the scope.
- On an existing route, keep its qualification. Pass `qualified: cur?.qualification === "live-qualified"` or skip `applyRoute` when a route exists and env prices or kind are unchanged.
- Write audit rows with `actor: "env-seed"` and reasons `ROLE_SET` / `BUDGET_SET` / `ROUTE_QUALIFIED`. Give `applyRoute` an `actor` parameter.
- Alternative: keep the overwrite, but only when the env value changed since the last seed. Store the last-applied values.
- Document the chosen rule in README §12.

### I-3 The documented live stack never receives the model variables, so per-model e2e and `achl:live --model` are not runnable as documented
`deploy/docker-compose.yml`: the `e2e` service (lines 109-131) and the `app` service (lines 139-180) list explicit `environment:` keys and have no `env_file`. None of the following are forwarded:
- `AGENT_MODELS`
- `AGENT_MODEL_<NAME>_*`
- `ACHL_EDITOR_MODEL`
- `ACHL_BUDGET_USD_PER_DAY`

README §12 says to put them in `.env`, but the README's live path (lines 126-129, 273-275) runs inside these compose services. The results:
- `docker compose --profile e2e run --rm e2e npm run e2e -- --live-sandbox --all-models` fails with "no models configured".
- The `app` service never seeds the models.
- `docker compose exec app npx tsx scripts/achl-live-loop.ts --model x` cannot find them.

README §12 also does not show the compose form of the per-model commands.

**Fix:**
- Add `env_file: [{ path: ../.env, required: false }]` to `app` and `e2e`. The e2e launcher already replaces the token and master key per run.
- Alternatively, list the variables for the three example names explicitly. They are dynamic names, so `env_file` is the practical choice.
- Add the compose command lines to README §12.

## Minor

- **M-1 Frontier accepts non-public https hosts** (`app/env-models.ts:72`). Accepted: `https://169.254.169.254/latest/`, `https://127.0.0.1/` (probe). Such a host gets `region remote`, `localOnly 0`, and the real API key is sent there. The env is operator-trusted, so this does not open a new SSRF, but it mislabels the route and is an easy misconfiguration. **Fix:** for frontier, reject when `isPrivateHost` or the host is link-local (`169.254/16`, `fe80::/10`), `0.0.0.0/8`, `::`, or IPv4-mapped IPv6.
- **M-2 Validated and stored forms differ** (`app/env-models.ts:75` checks `url.hostname`; `:88` stores `rawUrl`). For example, `http://0177.0.0.1/`, `http://10.0.0.1%2e/` and `http://127.0.0.1\@evil/` are stored and allowlisted raw. This is consistent today only because every consumer uses WHATWG. **Fix:** store and allowlist a canonical `url.origin + url.pathname` (trailing `/` trimmed), or reject when the raw value differs from it.
- **M-3 `achl:live --model` looks the provider up by name only** (`scripts/achl-live-loop.ts:240`). On a DB booted without `AGENT_MODELS` it can pick a UI provider with the same name. It also does not check that the editor role equals `ACHL_EDITOR_MODEL`'s provider (the report notes this). **Fix:** `... WHERE name = ? AND env_managed = 1`. When `ACHL_EDITOR_MODEL` is set and `roleProvider(db,"editor")` is not that name's id, add a `blocked` entry.
- **M-4 The boot conflict error comes after side effects.** It is thrown after `app.listen(mgmt)` (`main.ts:213`) and after `seedAchl` (`:218`). An embedding caller that catches it, such as `runModelSmoke`, where `running` stays null, leaks the listener. **Fix:** check name conflicts (`SELECT name FROM providers WHERE name IN (...) AND env_managed = 0`) right after `new ProviderStore` in `startServers`, before listening.
- **M-5 The per-model smoke passes on `status === "completed"` alone** (`scripts/e2e.ts:153`). Nothing proves a call reached the env model. Unlike the default mode, it writes no evidence file. **Fix:** require at least one proxied call or recorded usage for the session (grant totals or usage events). Write `reports/e2e-<ts>/models.json` with name, kind, status and cleanup only (no URL or key).
- **M-6 Env-managed rows have no UI guard** (`store.ts:258` `update`, `:294` `delete`).
  - A UI rename makes the next boot insert a second row and log the old one as "no longer env-managed" forever.
  - UI edits are overwritten at the next boot.
  - A UI delete orphans route and cells by the old id.
  
  **Fix:** reject PATCH/DELETE of `env_managed = 1` rows with `409 env_managed`, or at least expose `envManaged` in `toPublic` so the UI can show the row read-only.
- **M-7 The "no longer env-managed" message is misleading** (`app/env-seed.ts:26`). Once the model leaves env, its URL also leaves the allowlist, so `resolve()` refuses the row ("provider endpoint is no longer allowed"). "It stays in the database" suggests it still works. The line also repeats on every boot. **Fix:** reword it to "...stays in the database; its endpoint is no longer allowlisted unless listed in AGENT_PROVIDER_ALLOWLIST / AGENT_TRUSTED_LOCAL_URLS".
- **M-8 `ACHL_BUDGET_USD_PER_DAY` names a daily budget but sets a lifetime ceiling.** The existing ceiling is a total: `SUM(amount_micro)` over all `achl_charge` with no date window. FR-LRN-06 asks for an explicit per-scope daily ceiling (a pre-existing gap). With the env name, operators will expect a daily reset. Instead, learning blocks permanently after the first N USD, because re-applying the same value each boot does not help. It fails closed and README §12 documents it, so this is Minor. **Fix (owner call):** rename to `ACHL_BUDGET_USD` (accept the old name as an alias), or add a UTC-day window to the spend sum and keep the name.
- **M-9 Lenient numerics** (`app/env-models.ts:45,103`).
  - `Number()` accepts `0x10` (= 16) and `1e3`.
  - The budget has no upper cap: `1e12` gives `ceiling_micro` = 1e18, which is above `Number.MAX_SAFE_INTEGER`.
  
  **Fix:** match `/^\d+(\.\d+)?$/` before `Number`, and cap the budget (for example ≤ 1e6 USD), like the price cap.
- **M-10 Argument and test gaps.**
  - A typo flag such as `--models x` is ignored and silently runs the scripted (live) e2e. **Fix:** in `parseModelArgs` (`scripts/model-args.ts:15`), reject any `--model*` / `--all-model*` that is not exactly a known form.
  - The `isPrivateHost` tests lack the dangerous forms the code already rejects (`0.0.0.0`, `169.254.x`, `::ffff:` mapped, `fe80::`) and the decimal/octal forms it accepts. Add them as regression guards.
  - The `startServers` → `seedEnvModels` wiring (ACHL on, ACHL off, persisted emergency) has no test.

## ⚠️ Cannot verify

- Whether `host.docker.internal` (the `.env.example` local URL) resolves inside a `network_mode: host` container on the owner's Docker Desktop. If it does not, use the VM/gateway IP for the local model.
- Live behaviour of the per-model smoke and of `achl:live --model` against real endpoints. This was not run, by instruction.
  - Includes whether a real model completes "Create hello.txt".
  - Includes whether a strict provider rejects `stream_options.include_usage`, which README known limits says would hold promotion.
- Whether the Playwright live specs depend on the exact provider list (the I-1 impact size). The fix is cheap either way.
- Full-suite counts in the report (747 passing). I ran only the two OW7 test files (38/38).
