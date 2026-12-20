# OW7 — env-seeded models (3 models, frontier vs local) + per-model e2e entry points. Worktree `.worktrees/achl-ow7`, branch `achl/ow7`.

Owner request: add 3 models by env, each with its own endpoint and key, with config marking frontier vs local (self-host),
so e2e can be run per model type. Owner will RUN e2e later himself — you must NOT run e2e, docker, or any live/model call.
Owner rule (binding): model call info comes from the DATABASE at runtime. Env only seeds the DB at boot.

## Step 0 — finish the in-progress merge
The worktree is mid-merge (feat cf0b9d0 + achl/ow4): `sample-code/scripts/achl-live-loop.ts` conflicts. Keep both sides:
OW3's solver lookup (cell's pinned profile `<provider>/<model>@<rev>`, first PRICED qualified route) and OW4's `--local`
mode. Resolve, `npx tsc --noEmit`, commit the merge.

## Env format (approved by owner)
```
AGENT_MODELS=frontier,openweight,local        # names; order = e2e order; [a-z0-9_-], ≤ 8 entries
AGENT_MODEL_<NAME>_KIND=frontier|local
AGENT_MODEL_<NAME>_BASE_URL=...
AGENT_MODEL_<NAME>_MODEL=...
AGENT_MODEL_<NAME>_API_KEY=...                # optional for local
AGENT_MODEL_<NAME>_PRICE_IN_USD_PER_MTOK=...  # required for frontier; local defaults 0
AGENT_MODEL_<NAME>_PRICE_OUT_USD_PER_MTOK=...
ACHL_EDITOR_MODEL=<name>                      # editor role
ACHL_BUDGET_USD_PER_DAY=<number>              # learning budget
```
<NAME> in env = upper-cased name. Validation at boot fails fast with a clear message naming the variable (never echoing
the key). KIND rules:
- frontier: BASE_URL must be https; added to the provider allowlist automatically; route region `remote`, localOnly 0;
  missing/invalid price → refuse to boot.
- local: http allowed only for loopback or private-network hosts (127/8, 10/8, 172.16/12, 192.168/16, ::1,
  host.docker.internal); added to trusted local URLs; route localOnly 1; price defaults 0.
Seeding: idempotent upsert of the provider by name through the existing ProviderStore (key encrypted with the master
key; never logged); route qualification/pricing through the same code path as `PUT /routes/:providerId` (so OW3's
revision/bump rules apply); assign the editor role and budget through the existing role/budget code paths. Env removal of
a model does NOT delete it from the DB (log once that it is no longer env-managed). A provider created via UI with the
same name is not overwritten unless it is marked env-managed (store a flag/column) — refuse with a clear boot error.
Put the parsing/validation in one small module (e.g. `app/env-models.ts`) called from boot; unit tests for parsing,
validation errors, kind rules, idempotent reseed, key never in logs/errors.

## Per-model e2e entry points (do not run them)
- `npm run e2e -- --live-sandbox --model <name>`: uses that env model's DB provider instead of the scripted provider.
- `npm run e2e -- --live-sandbox --all-models`: runs per model in AGENT_MODELS order, prints `PASS/FAIL <name> (<kind>)`
  per model and a summary; exit non-zero if any fails. Default e2e (no flag) unchanged (test doubles).
- `npm run achl:live -- --model <name>`: live loop on that model (solver = that model's cell profile; editor =
  ACHL_EDITOR_MODEL). Precondition errors stay explicit ("blocked on Q-1: <missing>"), exit 2.
Unit-test the argument parsing and model selection (no network). Update `.env.example` (placeholders only), README
(how to add the 3 models, frontier vs local, how to run each e2e), docs/achl-ac-map.md if it lists commands.

Verify: sample-code `npx vitest run`, `npx tsc --noEmit`, web `npx vitest run` if web touched. No e2e, no docker.
