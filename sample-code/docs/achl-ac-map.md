# ACHL acceptance-criteria map

Spec: `specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md` ([A] AC-01..31) and `docs/superpowers/specs/2026-12-19-achl-learning-service-design.md` §12 ([D] gates). The sample has one learning scope (`local`).

Evidence classes are kept apart and never merged into a score:

- **Mocked**: scripted bridge, fake sandbox, fake checker, scripted provider, FakeBE. Proves logic, not a live system.
- **Local profile**: thresholds `10 / 3 / 5 %`, 10-minute canary stages (`ACHL_THRESHOLD_PROFILE=local`). The live loop ran once with the scripted provider only (see "Live gate"); no real-model run exists.
- **Internal only**: every release is `internal_only` (D-8). No official L3 score exists or is claimed.

Test names below are in `tests/achl/<file>.test.ts` unless a path says otherwise. "Learner" = `learner/tests/` (host run with `test_h2_demo.py` excluded and `PYTHONPATH=learner;harness2`: 81 passed, which includes the host-only `test_qualify.py` cited for AC-10, 11 and 19-22, and `test_study_arms.py`; the container run is a subset). "Rust" = `rust-lightweight-agent` suites listed under "Contract driver".

## [A] AC-01..28

| AC | Proof | Mocked | Local profile | Internal only | Status |
|---|---|---|---|---|---|
| AC-01 | `oneshot` "verified run writes one receipt and releases the slot" (grant revoked, sandbox destroyed, fresh session, pinned release); `resolve` "serves the canary only to buckets below percent..." | yes | – | – | live (scripted provider): a receipt per family (step 1) and charges on registered providers (step 9); grant revocation, sandbox destruction, fresh session and pinned release are mocked only |
| AC-02 | `packages` "digest is sha256 of manifest bytes...", "rejects .py, .mjs and shebang items"; `releases` "G-2: the classified manifest must be the launching package; item hashes must match the catalog"; `deploy/test_achl_bridge.py` `test_achl_argv_is_exact_allowlist`, `test_bad_lease_refused_before_env_read` | yes | – | – | mocked |
| AC-03 | Capacity and mandatory-tool behaviour belong to the Rust client (`capacity_exceeded`). Rust `checks`/`routes` suites; BE side: `releases` "seed tool lists and limits: narrowed within the template ceiling", tool-expansion diff classes | yes | – | – | contract suites; not re-proven in the BE |
| AC-04 | `oneshot` "repair accepted only when v2 passes all checks", "failed repair returns v1 incomplete" | yes | – | – | mocked |
| AC-05 | `oneshot` "kill during agent stops grant and deletes sandbox without upload", "a destroy that cannot be confirmed keeps the slot pending and asks for a retry"; `receipt` "stale generation after retry", "stale epoch", "DB fence A/B"; `rollout` "a late receipt from a fenced attempt is rejected" | yes | – | – | mocked |
| AC-06 | `privacy.test.ts` (marker in prompt, upload name, upload content, tool output, output content, error string, on the studied cell with feedback, a forced gap and trigger volume on that cell; the marker and the sha256 of the upload and output bytes are absent from every `achl_*` table except `achl_file`, from internal API replies and logs, and from `dataDir` outside `files/`; `COUNT(*) > 0` guards on outbox, bucket, feedback, feedback_daily, gap and receipt). Mutation-checked: a hash planted in `achl_gap`, a marker planted under `catalog/`, and removing the feedback call each fail it | yes | – | – | mocked; "learner volume" and "editor inputs" are not separately scanned (the learner receives ids, numbers, fixture text and, in `alternateItems`, approved catalog text with its sha256: operator-curated, not user content) |
| AC-07 | `receipt` "duplicate contiguous", "crash after commit recovered by rescan", "lost wakeup recovered by sweeper"; `projector` "replay is idempotent: a second drain never double counts" | yes | – | – | mocked |
| AC-08 | **Out of scope for the sample:** one scope (`local`), no second partition. Partial: `triggers` "never pools two tenants"; `rollout` "scope_revoked on a cell with only a stable release drops it to the baseline", "scope_revoked with a stable and a canary drops both" | yes | – | – | partial (no second live partition) |
| AC-09 | Rust `study` suite (`BASELINE_DID_NOT_REPRODUCE`, `study_arms.run`); Learner `test_worker` (reproduction step); `internal-api` "M-3: evaluations and candidates need a reproduced study" | yes | – | – | contract + mocked |
| AC-10 | Rust `qualification` suite; Learner `test_qualify.py` (host) | yes | – | – | contract + mocked |
| AC-11 | `internal-api` "holdout fixtures hide expected properties", "M-13: holdout rollouts return only code, verdicts, numeric metrics and charge"; `checker` "a required check missing from results is unavailable, never pass"; Learner `test_qualify` `test_missing_grade_lowers_coverage_holds`, `test_zero_score_is_valid_not_missing` | yes | – | – | mocked |
| AC-12 | `internal-api` "candidate with scripts/ → rejected R3", "candidate switching approved skill → R1 eligible"; `releases` "code and plugin items are R3", "R3 with eligible evidence gives reject"; `packages` "rejects .py, .mjs and shebang items" | yes | – | – | mocked |
| AC-13 | `releases` "concurrent promote: two casDeployment calls with the same expectedRevision leave exactly one ok"; `rollout` "one of two compare-and-set writes at the same revision wins", "two approvals at one revision: the second loses" | yes | – | – | mocked |
| AC-14 | `rollout` "isolation violation fences immediately", "emergency rollback no queue no cache", "reverts a canary that declines more than 3 points", "a violating stable release is suspended..." | yes | – | – | mocked |
| AC-15 | `triggers` "denies a missing budget", "denies when spend is over budget"; `internal-api` "refuses a second study (409) and an unbudgeted one (402)", "B: the budget is re-checked inside the slot..."; `internal-api` "user run while editor session holds learning slot" (user path unaffected) | yes | – | – | mocked |
| AC-16 | `routes` "free-text chat creates no receipt", "validates the body, the template and each file against the template's permitted sources"; `files` "returns null on tie and on no match". The unauthorized remote write is a checker check (`web.action`, `office.safety`) | yes | – | – | mocked |
| AC-17 | `rollout` "ledger 90/100 exact denominator", "sum mismatch rejected", "absent runs freeze expansion", "missing monitoring holds expansion"; `projector` "infra codes are excluded from the denominator" | yes | – | – | mocked |
| AC-18 | First event: `projector` "expires raw data at 7 days, aggregates at 30 and decision audit at 90", "ordinary expiry keeps qualified evidence". Second event (evaluation evidence expiring without renewal forces fallback): **out of scope for the sample**, qualified evidence is kept (retention keeps studies, evaluations, releases) | yes | – | – | partial |
| AC-19 | **Official and external licensing: out of scope (D-8).** Internal-only path: `releases` "internal_only evidence is eligible without official coverage"; Learner `test_license_registered_exception_is_internal_only`, `test_unsupported_domain_registered_is_internal_only`, `test_unsupported_domain_unregistered_holds` | yes | – | yes | internal-only path mocked; official L3 coverage maps to D-8 |
| AC-20 | **External results are out of scope (D-8).** Rule logic only: Learner `test_external_fail_rejects_and_preserves_verdict`, `test_external_fail_after_canary_suspends_canary`, `test_external_fail_beats_later_outage` | yes | – | – | decision logic only |
| AC-21 | Learner `test_agent_crash_is_not_outage_holds`, `test_infra_below_retry_limit_schedules_retry`, `test_infra_verified_outage_at_limit_is_internal_only`, `test_infra_unverified_outage_holds`; `internal-api` "M-4: reason codes and score status must come from the fixed sets" | yes | – | – | mocked |
| AC-22 | `fixtures` "never lets a group cross splits", "no digest or agent-visible shape appears in both dev and holdout (seeded set)"; Learner `test_group_leakage_rejects`, `test_missing_negative_controls_hold`, `test_evidence_gates_follow_their_inputs` | yes | – | – | mocked |
| AC-23 | `releases` "approval comes from the DB, not the caller: unapproved or unknown items are novel text (R2)", "code and plugin items are R3", "maps a narrowed tool list plus an approved skill switch to R1"; `internal-api` "candidate with novel text → R2 review" | yes | – | – | mocked |
| AC-24 | `routes-policy` "mocked without live probe", "live-qualified with valid counters" (the two states are stored and reported separately). Live route round trips per provider (GPT, Claude, GLM, DeepSeek): **not run here, no provider** | yes | – | – | mocked; live round trips per real provider need a funded provider (not run); the scripted local route was qualified and priced live |
| AC-25 | `routes-policy` "enforce checks route row, revision, region and format", "enforce denies unqualified route states", "production wiring: startServers enforces policy on achl grants, legacy untouched" | yes | – | – | mocked |
| AC-26 | `routes-policy` "usage known from SSE tail, bytes untouched, include_usage added", "default purpose is run; policy denial blocks forwarding"; `tests/proxy.test.ts` (transport). Fragmented-call replay against a real provider: not run | yes | – | – | mocked |
| AC-27 | `routes-policy` "enforce: unbound grant denied, achl grant always drift-checked"; the lesson is bound to its profile (design §6); `resolve` "G-1: a stable or canary release whose manifest mismatches the cell identity... is not served" | yes | – | – | mocked |
| AC-28 | `routes-policy` "refuses cached > input", "refuses cached + reasoning > input", "refuses missing billed cost", "judgeRoute no-fault with null cost is held, not promotable"; `projector` "counts runs without usage as unknown, not zero tokens". Hidden hardware metrics: out of scope | yes | – | – | mocked |

AC-29..31 (standalone client, resource override, local output contract) belong to the Rust client and are outside the sample's AC-01..28 scope; the sample's one-shot contract covers a subset through the Rust `routes` and `checks` suites.

## [D] §12 gates

| Gate | Evidence | Class | Status |
|---|---|---|---|
| Unit and integration | `npm test`: 35 of 35 files, 685 tests pass. Learner `pytest` 81 passed on the host (test_h2_demo excluded) | mocked | green |
| Contract | see "Contract driver" below | contract | 5 suites green; `achl_lifecycle` from a `3beae1f~1` archive |
| [H] compatibility | Learner `test_h2_demo.py` (container only: needs `fcntl`) is not in the host 81 | mocked | green in the container |
| Live loop (Docker) | `scripts/achl-live-loop.ts` (`npm run achl:live`) | local profile | `--local`: steps 1-6, 8, 9 PASS, 7 not run (below) |
| Single runtime (D-8) | Learner `test_preflight.py`; Dockerfile build check (no opencode/bun/claude/codex/gcloud); compose `learner` carries no provider key. The "proxy log" does not exist as a per-request log: a request is served only through a grant bound to a `providers` row (`proxy.ts` `store.resolve(grant.providerId)`), and live-loop step 9 checks sessions and metered charges against `providers` | mocked | partial; live process audit pending |
| Privacy (AC-06) | `privacy.test.ts` | mocked | green; learner volume and editor inputs not scanned separately |
| Output scan (D-12) | `deploy/checker/test_scan.py` (secret_blocked, pii_warn, scan_failed, clean; refusal with `FIRECRAWL_API_KEY`); `routes` "download refused while pending or blocked"; web `downloadState` (M-8) | mocked | green |
| Chat UX (D-10) | `web/e2e/achl.spec.ts`: first test passes; the verified-run test runs with `E2E_ACHL_SCRIPTED=1` (skipped in the plain default run) | mocked | partial |
| Mapping | this file | – | done |

## Live gate: `npm run achl:live -- --local` (2026-12-20, Docker Desktop, OpenSandbox 1.3.1)

Run against a live stack (compose project with `opensandbox-server`, `app`, `learner` and `scripted-provider`; README section 11 "Run the live loop locally"). The provider is the scripted local double (`tests/scripted-provider.ts`): no real model, no paid call. `--local` seeded it as the sole qualified, priced (3 / 15 USD per Mtok) solver route, assigned the editor role and set a 1 USD budget. Without `--local` and without those settings the script still exits 2 with `BLOCKED on Q-1` (`live-loop` tests); an unpriced sole route is now also reported (N-9b).

| Step | Result |
|---|---|
| 1 one run per family reaches a receipt | **PASS** (5 families). Caveat: the receipt exists, not that every check passed. The scripted solver only solves the office family; the other families end `incomplete CHECK_UNAVAILABLE` or fail their checks |
| 2 seeded `OFFICE_COVERAGE` trigger (local profile) | **PASS** |
| 3 a study is leased | **PASS** (the learner container, over the loopback learner API) |
| 4 cheap arm produces an R0 or R1 release | **PASS** (R1; the `single_workflow` arm swaps the parent's `workbook-enumerate` for the approved alternate `workbook-reconcile`; baseline rollouts reproduced `OFFICE_COVERAGE`, candidate rollouts verified) |
| 5 canary starts automatically | **PASS** |
| 6 forced rollback | **PASS** (`canary_reverted`, candidate suspended) |
| 7 editor R2 candidate waits in review | **not run**: the script runs it only when step 4 fails. The editor path (plain-mode agent editing skill text through the scripted provider) was not exercised |
| 8 audit shows every step | **PASS** |
| 9 every loop run names a registered provider; study spend is metered | **PASS** (91 metered charges) |

Study spend 0.1443 USD of the 1 USD budget. Live defects found and fixed on the way (each one blocked every verified run): the ACHL sandbox image ran execd as `agent` (`mkdir /achl: permission denied`; `Dockerfile.achl` first ran execd as root; fix round 1 reverted to `USER agent` with `/achl` created at build time, because a root execd is reachable from the agent), and verified runs used `AGENT_SANDBOX_IMAGE` instead of `ACHL_SANDBOX_IMAGE` (no bridge in the plain image; `app/main.ts` now gives the one-shot its own ACHL client).

Task 7 owner open points, now live:

- **execd loopback probe (Q: is execd reachable from uid 1000?)** Yes. In a live checker sandbox, `127.0.0.1:44772` accepted a connection from uid 1000 (`scripts/checker-live.ts` step A: exit 4 `reachable:127.0.0.1:44772`), so the old fail-closed probe blocked every checker run. Mitigation: the checks and the probe run as uid 1000 in their own user + network namespace (`setpriv` + `unshare -Urn`, `deploy/checker/netns-exec.sh`), requested with the server extension `bootstrap.execd.isolation` (it removes seccomp/apparmor and adds SYS_ADMIN so uid 1000 may create the namespace; the wrapper then installs a seccomp filter (no nested userns / mount syscalls, clone3 -> ENOSYS) so untrusted code cannot nest another one, runs python with `-I -S` from `/`, and the scan runs through it too; proofs D0-D3b and the node:24 re-run are owner-run, see `ow-4-report.md` Fix round 1). Step B: the same probe through the wrapper reports `blocked` (its own loopback control listener still works); step C: `createCheckerSandbox` with isolation returns a trusted result (`prof.artifacts` pass, scan clean). `unshare -n` as root and iptables were not usable (no `CAP_NET_ADMIN`/`CAP_SYS_ADMIN`; the server only grants the latter through the isolation extension, and the image has no iptables). Trade-off: the checker container runs without seccomp/apparmor confinement; its root only runs our run-checks, the untrusted code runs as uid 1000 with no capabilities and `no_new_privs`.
- **`networkPolicy` on a docker user-defined network** is rejected by the server (`SANDBOX::INVALID_PARAMETER`), so the checker could not be created at all. `ACHL_CHECKER_NETWORK_POLICY=off` omits it (egress stays blocked by the host firewall, and by the empty namespace for the checks).
- **`writeFiles` owner, `commands.run` uid/gid**: exercised by provisioning a live ACHL sandbox (verified with the earlier root-execd image; the agent-owned layout that replaced it is owner-run to re-verify: agent-owned `/achl` created at build time, agent-owned grant files, bridge started as uid 1000, `PROBE_SCRIPT` as uid 1000) and by the checker run (root-owned inputs). The `logs.stdout` newline join is exercised by the probe and checker outputs (single-line JSON parsed).
- Not verified: execd on non-loopback interfaces of the checker, and the SDK `secureAccess` option (Kubernetes only).

## Spec deviations and rulings

- **P-2 (sweep origin).** The design writes sweep rollouts as origin `eval`. They are written as origin `sweep` (`app/achl/sweep.ts`, `tests/achl/sweep.test.ts`). Triggers count every origin except `eval` (`triggers.ts`), so a sweep counts and study fixture rollouts (`eval`) never do. The canary ledger ignores `eval` and `sweep` (`rollout` "eval and sweep buckets do not count against the canary"). Operator traffic (`synthetic_traffic`) counts like user traffic for the canary and is labelled in the admin cells view (`runsByOrigin`).
- **Alternate skill text in the lease reply.** The brief asked for ids and digests; the lease reply also carries the approved catalog text of the family's other skill (the same class of content `parentRelease.items` already carries), because the learner must write the skill file into its tree. No run, user or tool data is in it.
- **Lease heartbeat (carried note 4).** Not implemented: every request on a live study extends its 30-minute lease in the BE (`touch` in `liveStudy`), every rollout, editor session and evaluation is such a request, so a long `run_domain` keeps the lease fresh. Harness² runs two phases at once (`PHASE_WIDTH = 2`) and the BE serialises them (`QUEUE_CAP = 2`), so the learner's read timeout is `LONG_TIMEOUT = 2400` s, long enough for the second request to wait for the first and then run. The remaining gap (a single request that waits longer than 30 minutes for the learning slot) is bounded by `QUEUE_CAP = 2`.
- **Learner start-up names.** The compose service sets `AGENT_LEARNER_URL` and `AGENT_LEARNER_TOKEN`; the worker now reads those (the older `ACHL_BE_URL` and `ACHL_LEARNER_TOKEN` still work) and uses `/data` as its default root.

## Step 5 results (2026-12-20, this branch)

| Command | Result |
|---|---|
| `npm run typecheck` | pass (no output) |
| `npx vitest run` | 36 of 36 files, 719 tests pass (after merging feat and OW4 fix round 1; `rollout` "isolation violation fences immediately" no longer depends on the calendar day) |
| `npm --prefix web test` | 3 files, 30 tests pass |
| `npm run e2e` | 10 passed, 1 skipped (`achl.spec.ts` verified-run test is skipped in default mode); `E2E_ACHL_SCRIPTED=1 npm run e2e`: 10 passed, 1 skipped (the verified-run test runs, the ACHL-off test is skipped); live (`--live-sandbox`, compose `e2e` service): 10 passed, 1 skipped, 0 remaining sandboxes |
| `python -m unittest deploy/test_achl_bridge.py deploy/checker/test_scan.py` | 37 tests OK, 18 skipped (the checker venv packages are not on the host Python) |
| learner `PYTHONPATH="learner;harness2" python -m pytest learner/tests -q --ignore=learner/tests/test_h2_demo.py` | 81 passed, 13 subtests passed (the container run, `docker compose --profile learn run --rm --entrypoint python learner -m pytest -q /app/tests`, includes `test_h2_demo.py` and is a different subset) |
| `npm run achl:live -- --model <name>` / `npm run e2e -- --live-sandbox --model <name>` / `--all-models` | env-seeded models (README section 12): unit-tested argument parsing, selection and seeding (`tests/env-models.test.ts`); **not run live** (owner runs them) |
| `npm run achl:live` | without `--local` and Q-1 settings: `BLOCKED on Q-1`, exit 2. With `-- --local` on the live stack: see "Live gate" |

## Contract driver (Task 15)

Driver: `scripts/achl-contract-driver.mjs` (revision `achlsvc-0.3.0`), run from `rust-lightweight-agent/`:

```powershell
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path ..\sample-code\scripts\achl-contract-driver.mjs)
$env:ACHL_REQUIRE_REAL_DRIVER = "1"; $env:ACHL_EXPECTED_DRIVER_REVISION = "achlsvc-0.3.0"
node --test benchmarks/achl/study.test.mjs benchmarks/achl/qualification.test.mjs benchmarks/achl/rollout.test.mjs benchmarks/achl/routes.test.mjs benchmarks/achl/checks.test.mjs
cargo test --locked --test achl_lifecycle
```

Counts: study 2/2, qualification 3/3, rollout 2/2, routes 3/3, checks 10/10, achl_lifecycle 2/2 tests (16/16 cases), live-qualified 0.

Caveat (owner open point): `achl_lifecycle` 16/16 was run from a `3beae1f~1` archive of `rust-lightweight-agent`, not in-tree. The owner commit `3beae1f` breaks the Rust library compile (`src/adaptive.rs:189`), so `cargo test --locked --test achl_lifecycle` cannot run at HEAD until the owner fixes it. The test file and `tests/fixtures/achl/lifecycle.json` are byte-identical between `3beae1f~1` and HEAD, and the test only spawns the driver.
