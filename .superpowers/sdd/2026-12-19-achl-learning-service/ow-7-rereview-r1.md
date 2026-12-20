# OW7 re-review r1 (fix 06d21cf..a2dca80, worktree .worktrees/achl-ow7)

Read-only. Ran one offline probe of `parseEnvModels` (frontier URL forms, no network); no tests, docker, e2e or model call.

## Finding Verdicts

- **I-1 `--live-sandbox` (no `--model`) seeds env models into the scripted instance** — ADDRESSED. `scripts/e2e.ts:244` sets `envModels: undefined` after the `loadSettings` spread, so `startServers` -> `seedEnvModels` returns early (`app/env-seed.ts:269`) and no real provider/key enters the scripted DB. Residual (Minor, see N-1): `loadSettings` still parses `AGENT_MODELS` there (`app/config.ts:148`), so an invalid value still aborts the scripted live run; no launcher test (stated gap).
- **I-2 Every boot re-applies route/role/budget, unaudited** — ADDRESSED. `app/env-seed.ts:276-311`: route re-applied only when no route exists or `hash(id, model, kind, priceIn, priceOut)` changed; editor only when no role or `hash(id)` changed; budget only when no `study` row (`LEARNING_BUDGET_KIND = "study"`, `budget.ts:7`) or `hash(budgetUsd)` changed. Fingerprints in `achl_meta` contain no key and nothing derived from the key (no key hash). Audit actor `env-seed` for ROLE_SET/BUDGET_SET (inside `tx`) and for the route via the new `applyRoute(..., actor)` (`admin.ts:92,116`). Test `tests/env-models.test.ts:810-830` covers un-qualify/budget 0/role move surviving a restart, changed env re-applying, and actor set. Nit: route `remember` runs outside `applyRoute`'s tx (crash in between = one extra re-apply, harmless).
- **I-3 Compose never forwards the model variables** — ADDRESSED. `deploy/docker-compose.yml` `e2e` and `app` get `env_file: [{path: .env, required: false}]` (deploy/.env); compose still works with no `.env`, on Compose >= 2.24 (see N-2). README §12 shows the compose commands.
- **M-1 frontier accepts non-public hosts** — ADDRESSED for every class asked: probe rejects `169.254.169.254`, `169.254.169.254.`, `127.1`, `0x7f.1`, `2852039166`, `0251.0376.0251.0376`, `10/8`, `0.0.0.0`, `100.64/10`, `[::ffff:169.254.169.254]`, `[0:0:0:0:0:ffff:a9fe:a9fe]`, `[::ffff:0:7f00:1]`, `[fe80::1]`, `[fc00::1]`, `[::]`, `[::1]`, `api.example.com.`, userinfo, `127.0.0.1\@host`. Residual gaps (Minor, operator-trusted env): accepted `[::7f00:1]` / `[::a9fe:a9fe]` (IPv4-compatible ::/96), `[64:ff9b::a9fe:a9fe]` (NAT64), `[2002:a9fe:a9fe::1]` (6to4), `[fec0::1]`, `foo.localhost`, `224.0.0.1`, `255.255.255.255`, `198.18.0.1`. Fix: in `isNonPublicHost` (`app/env-models.ts:143`) also reject `^::[0-9a-f]` IPv6 with no other prefix, `64:ff9b:`, `2002:`, `fec`-`fef`, hosts ending `.localhost`, and IPv4 `a >= 224 || (a === 198 && (b & 0xfe) === 18)`.
- **M-2 validated vs stored URL differ** — ADDRESSED. `normalizeUrl` (`env-models.ts:157`) is stored in `EnvModel.baseUrl`, pushed to the allowlists (`config.ts:151`), written to `providers.base_url` (`store.ts:243-248`) and matched exactly by `isBaseUrlAllowed` in `resolve`; the key is re-encrypted with AAD = id + normalised URL each boot, so 06d21cf rows with raw URLs migrate.
- **M-3 `achl:live --model` name-only lookup / editor not checked** — ADDRESSED (`scripts/achl-live-loop.ts:240,246`). Nit: the editor check reads `process.env.ACHL_EDITOR_MODEL` while settings come from the injected `env` (`:201`); use `env.ACHL_EDITOR_MODEL`.
- **M-4 conflict error after listen** — ADDRESSED for the conflict (`main.ts:170-176`, store closed on throw, before `app.listen` at `:219`). Other seed errors still throw after listen (nit).
- **M-5 smoke passes on `completed` alone** — ADDRESSED. Fresh `GrantStore` per smoke passed to `startServers` (`e2e.ts:536,551`); totals keyed by run id = session id (`runs.ts:460` `grants.issue(sessionId, ...)`), kept after revoke (`proxy.ts:143-152` never deletes `totals`), cleared only on re-issue for the same id; the temp DB holds only this model (`AGENT_MODELS: m.name`). Another session or model cannot satisfy `input + output > 0`. `models.json` has name/kind/status/error only.
- **M-6 no guard on env-managed rows** — ADDRESSED at the API (`store.ts:267`, `update`/`delete` -> 409 `env_managed`; the only other `UPDATE providers` is `upsertEnvProvider`). `envManaged` not in `toPublic`, so the UI offers edit/delete that 409 (stated gap, Minor).
- **M-7 misleading "no longer env-managed" line** — ADDRESSED (`env-seed.ts:315`); still repeats every boot (nit).
- **M-8 `_PER_DAY` name vs total ceiling** — ADDRESSED per ruling: `ACHL_BUDGET_USD`, README says total; no `BUDGET_USD_PER_DAY` left in code/docs/compose/.env.example.
- **M-9 lenient numerics / no budget cap** — ADDRESSED (`env-models.ts:154,168,229-230`; tests for `0x10`, `1e3`, `2000000`).
- **M-10 flag typos / host tests / wiring test** — ADDRESSED for flags (`model-args.ts:20`) and host regression tests. Wiring test still missing; by reading `main.ts:220-229,269`: ACHL on -> seeded with `achlDb` after `seedAchl`; persisted emergency (`settings.achlEnabled` false) and ACHL off -> providers only via `:269`. Correct.

## New Breakage in the Fix Diff

- **N-1 Minor — `env_file` widens what reaches the scripted `--live-sandbox` run.** It forwards all of `deploy/.env` to the `e2e` container. Effects:
  - `ACHL_ENABLED=1` and `AGENT_LEARNER_TOKEN` (which README §11 puts in `deploy/.env`) now flow through `loadSettings` into the scripted live settings (`e2e.ts:234-244`, only the URLs and `envModels` are overridden). Before, that run had ACHL off; now it has ACHL on and a learner listener on 8789. The impact on the Playwright live specs cannot be verified.
  - An invalid `AGENT_MODELS` aborts that run (the I-1 residual).
  - The real `AGENT_MASTER_KEY_B64`, `AGENT_OPERATOR_TOKEN` and `AGENT_MODEL_*_API_KEY` now enter the Playwright child env (`e2e.ts:312` `...process.env`). The comment at `e2e.ts:226` says the run never uses the operator's real credentials. Playwright does not dump env into its reports by default.
  - Fix: in the live branch pass `AGENT_MODELS: ""` to `loadSettings` and override `achlEnabled: false, learnerToken: null` (unless ACHL-on is intended). Strip `AGENT_MODEL_*`, `AGENT_MASTER_KEY_B64`, `AGENT_OPERATOR_TOKEN` and `AGENT_LEARNER_TOKEN` from the Playwright env.
- **N-2 Minor — `env_file` long syntax (`path`/`required`) needs Docker Compose >= 2.24.0.** Older Compose rejects the whole file. State the minimum version in README §12.

No new Critical or Important.

## Out-of-Scope Observations

None.

## Verdict

**Fix round:** All findings addressed, no new Critical/Important breakage. Minor residuals remain open:
- N-1, N-2;
- the M-1 IPv6-embedding, `.localhost` and multicast gaps;
- the M-3 `process.env` nit;
- the missing `envManaged` in the UI;
- the missing wiring and launcher tests.
