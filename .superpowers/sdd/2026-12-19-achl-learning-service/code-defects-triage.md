# Code-defect triage of deferred / parked items (head a8d831b)

Reviewer: Opus 5.5, read-only. Worktree `.worktrees/achl`, branch `feat/achl-learning-service` @ `a8d831b`.
Sources: `progress.md` (every deferred / parked / residual / Minor / Deferred SECURITY / Note→ line), `final-rereview.md` (N-1..N-10, O-1..O-3), `final-review-A/B.md` carries, `final-fix-report.md` OWNER list, OW1..OW7 review / re-review "New issues", "Out of scope" and "Minor" sections, `final-minors-report.md`, README §10 and the ACHL "Residual" / "Known limits" paragraphs.
Method: every item checked against the code at a8d831b (file:line below are at a8d831b). Nothing was run; no file other than this one was written.

Classes: **FIXED** (resolved later, cite) · **BUG** (still present, code-fixable without an owner decision) · **OWNER** (needs owner / product decision or infra outside the repo) · **WONTFIX** (no behavioural effect, or fail-closed by design).

## 0. Special-attention items

| Item | Class | Finding |
|---|---|---|
| Task 9 "deferred SECURITY": detect-secrets `scan_file` swallows IOError → file scans clean | **FIXED** | `deploy/checker/scan.py:60-67` re-reads the temp copy before `SecretsCollection.scan_file` and raises `Failed("SECRET_SCAN_FAILED")` when non-empty text reads back empty; any exception there maps to `scan_failed` (`scan.py:160-163`); `utf8_mode` guard `scan.py:144-145` + `_ensure_utf8` re-exec close the decode-swallow path. Residual (not a bug): a TOCTOU window between the probe and detect-secrets' own `open` of a file we just wrote in our private `TemporaryDirectory`; optional hardening = feed lines in memory (`detect_secrets.core.scan._process_line_based_plugins`, private API, pinned 1.5.0). |
| final-rereview N-1 (receipt-less lapsed/killed runs `cancelled` → quality denominator; one Cancel reverts a canary) | **FIXED** (OW2) | `app/achl/rollout.ts:86-114` counts lapsed/ended receipt-less runs and receipted infra codes as `interrupted`; quality rate = verified/(verified+failed) (`rollout.ts:117-118`); decline gate only when both arms reach `min.runs` eligible runs (`rollout.ts:44-48`, = O-1). Operational guard separate (`rollout.ts:50-52, 408-411`). |
| OW1 residual: `code.tests` reporter-file forge | **OWNER** (infeasible as a code fix) | See §1. |
| Task 10 `MACRO_TYPES` regex over raw XML (UTF-16 / `&#x..;` bypass) | **BUG** Minor (security, defence in depth) | `app/achl/files.ts:109,146-147` — see B2. |
| T5 utf8 chunk split in the usage-scan buffer | **WONTFIX** | `app/proxy.ts:71` decodes per chunk, so a split multi-byte char becomes U+FFFD. Multi-byte chars can only occur inside JSON string values, a U+FFFD there keeps the line valid JSON, and the `usage` keys/numbers are ASCII; `MAX_LINE` counting UTF-16 units is a cap, not a parse. No usage value can change. |
| openAchlDb handle leak / mgmt listener left open | **BUG** Minor ×2 (listener half FIXED) | `openAchlDb` now runs before `app.listen` (`app/main.ts:185` vs `:219`), so its throw no longer leaves the listener open. Still present: the `DatabaseSync` handle leaks when anything after `new DatabaseSync` throws (`app/achl/db.ts:159-184`, B19), and in `startServers` a throw from `openAchlDb` leaks the `ProviderStore` (`main.ts:169,185`) while a throw from `seedAchl`/`seedEnvModels`/`seedBaselineReleases`/proxy `listen` (`main.ts:221-251`) leaves the mgmt listener, store, ACHL db and `RunLifecycle` alive (B20; also OW7 M-4 nit). |
| GrantStore pruning | **BUG** Minor | `app/proxy.ts:103,143-153`: `totals` is deleted only on re-issue of the same run id (`:130`); `revoke` never removes it → one entry per run forever. Readers run right after revoke (`oneshot.ts:544,779,940`, `scripts/e2e.ts:158`), so a delayed delete is safe — B3. |
| 1-in-789 vitest flake | **BUG** Minor (test), likely culprit identified | Most likely `tests/achl/internal-api.test.ts:689-705` "B: at most two requests per study wait for the slot (429)": it sleeps a fixed 50 ms for `second` to reach `queued()` (`internal-api.ts:496-500`) before sending `third`. Under parallel load the second HTTP request can take >50 ms; `third` then sees `n=1`, is admitted, blocks on the held slot, and the test hangs to its 5 s timeout (fails). Same 50 ms pattern at `:681` is benign (402 either way). Other fixed-sleep suspects, lower likelihood: `tests/proxy.test.ts:434,461` (20/50 ms), `tests/achl/rollout.test.ts:399` (30 ms), `tests/achl/bridge-client*.test.ts` (300-1500 ms windows), `tests/agent.test.ts:336` (`vi.waitFor` default 1 s on a 20 ms timer). — B17. |

## 1. OW1 residual: is a stronger `code.tests` mitigation feasible?

Current design (`rust-lightweight-agent/benchmarks/achl/checks.mjs:1004-1088`): `node --test --test-isolation=none` with a trusted preload, verdict read from `--test-reporter-destination` files.

Options examined:
1. **Reporter in a separate process/uid the tests cannot write to.** The only way to get the reporter out of the deliverable's process is `--test-isolation=process`: the trusted parent runner writes the reporter file and the deliverable runs in a child. But (a) Node spawns that child itself with the parent's uid (no hook to wrap it in `setpriv`), so the child can still open the reporter path (it is in the parent's argv, readable via `/proc/<ppid>/cmdline`) or write through `/proc/<ppid>/fd/N` (same uid, dumpable → ptrace-read access is granted); and (b) the child→parent channel is the child's own stdout carrying Node's internal serialized test events, which a deliberate deliverable can forge. A different uid for the reporter requires replacing `node --test` with a custom harness — whose verdict would still be the self-report of the process that executed the deliverable.
2. **Permission model (`--permission` without fs-write).** The reporter writes from the same process, so whatever it may write, the deliverable may write; an already-open destination fd is writable via `fs.writeSync(fd)` (the model checks at open, not on fd writes).
3. **Nonce / signed summary.** Any secret given to the runner process is readable by the deliverable code in that process.

**Verdict: infeasible.** Every result channel originates in (or is writable by) a process that executes the deliverable's code with the same uid. The residual is inherent; the existing mitigation (layers against naive early exit + README rule "no promotion decision may rest on `code.tests` alone", `README.md:302`) is the right ceiling. Only a product change closes it: verdicts from checks that do not execute deliverable code, or human review for code-family promotions. → OWNER.

## 2. final-rereview (N-1..N-10, O-1..O-3) and final-review carries

| ID | Class | Evidence |
|---|---|---|
| N-1 | FIXED | §0 |
| N-2 queued learning work not halted at close | FIXED | `app/achl/oneshot.ts:228-239` (`closing`, loop until `active` empty), `:567` (`serial` throws `shutting_down`), `:597` |
| N-3 draft prune removes a reused draft | FIXED | `app/achl/packages.ts:183-186` (`utimesSync` on reuse) |
| N-4 fs deletes inside retention tx | FIXED | `app/achl/retention.ts:56-69` (unlink after commit, try/catch; `pruneDraftPackages` outside tx) |
| N-5 (a)-(d) PUT /routes semantics | FIXED (OW3) | `app/achl/admin.ts:88-127` (merge with stored row :104-115, revision bump on term change :116-117, price/caps/region/localOnly validation :92-93,107-113); (a) multiple solvers allowed by owner ruling (cell key carries profile) |
| N-6 revoke audit lacks admin/item | FIXED | `app/achl/admin.ts:502` |
| N-7 reconcile audit outside tx, `usd` unbounded | FIXED | `app/achl/admin.ts:478-485` |
| N-8 transient catch covers every OSError | FIXED | `learner/achl_learner/worker.py:59-62` |
| N-9 docs counts / live-loop price precondition | price: FIXED (`scripts/achl-live-loop.ts:63-71`); counts: WONTFIX (docs only: `docs/achl-ac-map.md:52,99` still say 685/719 vs 789 at a8d831b — fold into WP-3 if touched) |
| N-10 multi-line lesson round trip | FIXED | `learner/achl_learner/convert.py:84`, `adapter.py:65` |
| O-1 decline before min runs | FIXED | `rollout.ts:44-48` |
| O-2 runtime emergency leaves admin writes on | FIXED | `app/achl/admin.ts:135-143` (423 `emergency_off` except emergency/rollback/revoke) |
| O-3 monitoringMissing only on zero rows | FIXED | `rollout.ts:162-164` (receipted vs bucket runs per arm) |
| Final OWNER: learner can claim `reproduced` | FIXED (OW2 4a) | `internal-api.ts:437-446` requires a BE-recorded parent-arm evaluation on a study-code-tagged fixture |
| Final OWNER: latest-attempt-wins holdout | FIXED (OW2 4b) | `internal-api.ts` holdoutVerdicts aggregate (baseline any-pass, candidate all-pass) + 409 `server_regression` |
| Final OWNER: cell identity has no pinned solver; p95 bins | FIXED (OW3) | `releases.ts:641` `cellSolver`, profile `<provider>/<model>@<rev>`; geometric ×1.05 bins (`projector.ts`) |
| Final OWNER: Rust compile break 3beae1f | OWNER | out of scope; owner tree (`docs/achl-ac-map.md:120` caveat) |
| Final carry: `deletionConfirmed` always false | WONTFIX | not persisted to learning stores; `sessions.cleanup` tracks deletion |
| Final carry: silent tx nesting (`db.ts:186-199`) | WONTFIX | no caller nests `commitReceipt`/`drain`; a guard is speculative |
| Final carry: `revokeItem` leaves held releases | WONTFIX | safe: held is inert and admission re-checks `servableContent` (`rollout.ts:338`), which refuses revoked items (`releases.ts:399-403`) |
| Final carry: T10 flaky tests | see §0 flake / FIXED parts | agent.test fixed (`tests/agent.test.ts:336`), packages EPERM rename retried (`packages.ts:192-201`) |
| A-M6 GrantStore half | BUG | B3 |
| OW2 rereview N-1 (stable in-flight lowers bar) | FIXED (OW6) | `rollout.ts:408-411` |
| OW2 rereview / OW6 out-of-scope: stable-arm `absent` does not freeze | OWNER | `rollout.ts:404` freezes on candidate `absent` only; FR-REL-05 "same rules for stable" — at 95 % traffic the stable arm almost always has a live run, so freezing on it would stall every canary. Product call. |
| OW6 minor: stale comment `rollout.ts:32` ("verified / assigned") | WONTFIX (comment) — fold into WP-2 |
| OW2 M-5(a) day-granular bucket window | WONTFIX | documented accepted approximation `rollout.ts:125-127` |
| OW2 M-5(b) projector lag at ≥168 h → immediate `MONITORING_MISSING_7D` | BUG | B9 |

## 3. Task-level deferred minors (progress.md)

### Task 1
| Item | Class | Evidence / reason |
|---|---|---|
| `learning_slot` / `achl_check_code` carry no scope | OWNER | single-scope design; "owner may overrule" |
| openAchlDb handle leak on throw | BUG | B19 |
| `holdLock` helper never rejects if child exits early | BUG (test) | `tests/achl/db.test.ts:92-99` — B23 |
| `achl_study.status` no CHECK | WONTFIX | SQLite cannot add a CHECK without a table rebuild; every writer validates against `STUDY_STATUSES` (`internal-api.ts:430`) |

### Task 2
| Item | Class | Evidence / reason |
|---|---|---|
| `achl_fixture.body` no ALTER guard | WONTFIX | column is in the CREATE (`db.ts:14`); no pre-Task-2 DB exists |
| `listFixtures` JSON.parse on nullable body | WONTFIX | every writer stores a body (`fixtures.ts:278`, `admin.ts:389`, `contract/study.ts:35`) |
| templates.json missing family → opaque TypeError | WONTFIX | repo-controlled seed file |
| node:sqlite ExperimentalWarning | WONTFIX | cosmetic |
| fixtures.test name overclaims / tautological split test / code family exactly 2 holdout groups | WONTFIX | test naming / seed design, no runtime effect |
| status/origin only in JSON body | FIXED | `admin.ts` `setFixtureStatus` rewrites the body (`:394-…`) |

### Task 3
| Item | Class | Evidence / reason |
|---|---|---|
| concurrent identical builds: loser throws on rename | WONTFIX | `buildPackage` is synchronous; one writer process per `dataDir` (sweep refuses while the app runs, `scripts/achl-sweep.ts:26`) |
| rebuild compare skips symlinks | WONTFIX | Rust refuses at launch; dir is BE-written |
| binary fallback may use stale main-checkout build | WONTFIX | test tooling |
| crashed builds leave `packages/.tmp-*` | FIXED | `retention.ts:73-87` prunes any unknown dir older than a day |

### Task 4
| Item | Class | Evidence / reason |
|---|---|---|
| dropping item/lesson ref → R0 `context_bounds` | OWNER | risk-policy strictness ("owner call vs stricter") |
| `sameSet` ignores multiplicity | WONTFIX | `releases.ts:139` only separates "same" from `visibility_reduction`; expansion is checked by set membership first (`releases.ts:193-195`), so duplicates cannot hide an expansion |
| changed seed fragment → second stable release | FIXED | `seedBaselineReleases` refuses a fragment whose sha differs from the catalog row (`releases.ts:667-668`) |
| `achl_meta` no scope; concurrent-promote test one connection | WONTFIX | single-scope design (see T1 OWNER); test-only |
| GENERAL_CELL root keeps caller riskClass | FIXED | learner cannot target GENERAL_CELL (`internal-api.ts:179,383`) |
| registered cell without deployment row persists if seed throws | WONTFIX | next boot re-seeds idempotently (`releases.ts:684-711`) |
| `createRelease` check-then-insert not in tx | WONTFIX | synchronous single-process; callers already wrap in `tx` (`internal-api.ts:763`) |

### Task 5
| Item | Class | Evidence / reason |
|---|---|---|
| probe crash labelled QUOTA_EXHAUSTED | WONTFIX | `routes-policy.ts:69-72` disposition `held` is correct; reason set is contract-fixed |
| utf8 chunk split | WONTFIX | §0 |
| totals map never pruned | BUG | B3 |
| include_usage may 400 on strict providers | FIXED (doc) | README "Known limits" |
| route row ignores scope | WONTFIX | single scope (`SEED_SCOPE`) |
| fault-path cost accepts NaN/Infinity/negative | BUG | `app/achl/routes-policy.ts:61-62` — B39 (WP-1) |
| legacy wiring test weak assertion | WONTFIX | test-only |
| openAchlDb throw leaves mgmt listener open | FIXED (listener) / BUG (B20) | §0 |
| policy exception propagates out of forward | WONTFIX | Express 5 routes the rejected `forward` promise to the JSON error handler → 500 `internal_error`, request denied (`app/proxy.ts:204-209`) |

### Task 6 (bridge)
| Item | Class | Evidence / reason |
|---|---|---|
| TLS handshake on accept thread | WONTFIX | only the run's own agent can stall it (self-DoS); BE reconnect failure ends that run |
| `_drop_conn` before `replay_gap` check | WONTFIX | requires the bridge token; newest-wins is the documented same-uid residual (OWNER O3) |
| hardlink `st_nlink>1` | WONTFIX | bridge runs as the agent's uid: a hardlink exposes nothing the agent cannot `cp` |
| `inFlight` cleared only on `agent_end` with promptId | WONTFIX | wss-serve tags events with promptId at the pinned version **(unverified)**; mis-attribution only affects untagged events |
| `events()` single wake slot / dies on first Error | WONTFIX | single consumer by design; fail-closed |
| error code string in messages | WONTFIX | messages never persisted: oneshot maps any non-`Fail` error to `UNKNOWN` (`oneshot.ts:547`) |
| `abort()` with no pending entry → `not_running` rejects an unrelated request; non-rpc error frames reject an in-progress snapshot | BUG | `app/achl/bridge-client.ts:197-202,282-288` — B5 |
| exit frame does not reject pending | BUG | `bridge-client.ts:182-185` — B6 |
| `close()` does not wake the `events()` waiter | BUG | `bridge-client.ts:316-331` — B7 |
| leftover `snapshot_chunk` after abort | WONTFIX | bridge sends a snapshot synchronously on one connection and only to the current conn (`achl-bridge.py:193-204,113-116`); a rejected snap is preceded by its error frame, so no stray chunks follow |
| `onChildLine` event.type not checked | WONTFIX | consumers compare type strings; a non-string type is ignored |
| py suite not re-run in image | OWNER | infra (O21) |
| `test_real_binary_accepts_editor_argv` cannot fail | WONTFIX | test-only |
| `close()` during pre-auth reconnect window leaks socket | BUG | `bridge-client.ts:91-97,118-131` — B8 |

### Task 7 (checker)
| Item | Class | Evidence / reason |
|---|---|---|
| create timeout leaves sandbox id undefined | WONTFIX | orphan bounded by `CHECKER_TTL_SECONDS=120` (`app/sandbox.ts:542,571`) |
| CHECK_CODES mapping test overclaims | WONTFIX | test-only |
| floating node base / unpinned apt python3 | OWNER | image-pinning policy (O18) |
| checks.mjs says Node 24 vs image node:22 | FIXED | `Dockerfile.checker` pins `node:24-bookworm-slim` |
| probe target IP-literal (`[::1]` → ENOTFOUND reads as blocked) | **BUG Important** | `app/sandbox.ts:224-231,513-532` — B1 |
| execd not probed on non-loopback interfaces | WONTFIX | isolated netns has only `lo`; outer probe excludes execd by design (`sandbox.ts:586-592`) |
| runner private HOME / scan PATH | WONTFIX | scan already runs with `HOME: tmp` (`deploy/checker/run-checks.mjs:107`); untrusted code runs uid 1000 in an empty user+net ns |
| residual same-uid ptrace (T7 ruling) | FIXED | OW4 userns + seccomp (`deploy/checker/netns-exec.sh`) |

### Task 8 (receipt)
| Item | Class | Evidence / reason |
|---|---|---|
| repeated `UNPROCESSED_POST_EXPIRY_GAP` rows per retry | WONTFIX | `achl_gap` is write-only (no reader in `app/`) |
| `rescanCommitted`/`sweepOutbox` near-duplicate | WONTFIX | contract-driver only (`contract/lifecycle.ts:81-84`) |
| fractional generation → STALE not INVALID | BUG | `app/achl/receipt.ts:108-113` — B11 |
| invalid reason token throws before fencing | WONTFIX | internal callers pass enum tokens; throw = nothing written (fail-closed) |
| DB-fence reject reports `contiguousAckSeq` = ledger ack | WONTFIX | reporting field only; Rust contract suite green (20/20) |
| `achl_receipt.generation` without migration guard | WONTFIX | in CREATE (`db.ts:51`); no older DB |
| `stored.generation` unread on replay when no `achl_run` row | WONTFIX | production always has an `achl_run` row; contract path only |

### Task 9 (scan)
| Item | Class | Evidence / reason |
|---|---|---|
| deferred SECURITY IOError swallow | FIXED | §0 |
| context words shared across types (double label) | OWNER | rule design |
| checksum-only FP ceilings | FIXED (doc) | README "Output scan: measured quality" |
| O(n²) `list.index` | FIXED | no `.index(` left in `pii_rules.py` |
| secret lang tagged per line | WONTFIX | label only |
| package-lock integrity sha512 → `secret_blocked` | OWNER | usability vs fail-closed |
| file-name PII FPs; name ranges merged with content ranges | WONTFIX | fail-closed label; ranges are display-only |
| `.npmrc` `_authToken` without `npm_` prefix missed | OWNER | NpmDetector not in the spec list |
| entropy-only secrets in file names echoed | WONTFIX | the path is shown only to the run's own user; AR-1 holds for learning stores |
| DECODE_FAILED swallowed by broad excepts | WONTFIX | both paths fail closed (`scan.py:156-163`); code label only; unreachable after `_ensure_utf8` |
| gen_corpus `--report` in-process; only `-I` forwarded; child left running on timeout; jp.py/vi.txt not RED on cp1252 | WONTFIX | tooling / tests; run-checks kills the process group |

### Task 10 (one-shot, files)
| Item | Class | Evidence / reason |
|---|---|---|
| MACRO_TYPES bypass | BUG | B2 |
| deliverables cap checked before UTF-8 decode | BUG | `app/achl/oneshot.ts:486-498` — B21 |
| provisioning stage emitted twice on retry | WONTFIX | UI event duplication |
| solve tx outside try; no test for revoke/slot on moved-twice; M6 no tx failure test | WONTFIX | test gaps; code paths verified by reading (task-10-rereview) |
| M10 flaky agent.test | FIXED | `tests/agent.test.ts:336` |

### Task 11 (projector, budget, retention)
| Item | Class | Evidence / reason |
|---|---|---|
| duplicate drain paths receipt.ts vs projector.ts | WONTFIX | receipt.ts drain is contract-only |
| budget lifetime vs daily | FIXED (decided) | OW7 ruling: `ACHL_BUDGET_USD` = total ceiling (README §12) |
| `inCanary` trusted from caller | FIXED | `triggers.ts:158`, `internal-api.ts:393` |
| mixed line endings | WONTFIX | cosmetic |
| first_code bounded counter not projected (FR-DAT-02) | OWNER | spec requires a counter; schema/location undecided, no consumer (O9) |
| budget hook reads outside try | BUG | `app/achl/budget.ts:107-125` — B4 |
| retention stale-row check `o.created_at` vs `r.created_at` | WONTFIX | outbox and receipt rows are written in the same transaction |
| `in THRESHOLDS` prototype keys | BUG | `app/achl/triggers.ts:173` — B12 |
| SQLITE_BUSY counts as projector attempt | BUG | `app/achl/projector.ts:133-137` — B10 |
| module-global attempts map | WONTFIX | one ACHL db per process |
| `erase(study)` deletes unreconciled unknowns | OWNER | `retention.ts:174-175`: privacy erasure vs. budget accounting precedence (O8) |
| rescanCommitted/sweepOutbox single-tx stall | WONTFIX | contract-only |

### Task 12 (internal API)
| Item | Class | Evidence / reason |
|---|---|---|
| M-1 re-lease skips canary check | BUG | `internal-api.ts:389-392` — B13 |
| M-2 heartbeat with same status returns before extend | BUG | `internal-api.ts:429-436` — B14 |
| M-6 unknown paths / 413 / invalid JSON not audited | BUG | `internal-api.ts:809-819` — B15 |
| M-8 cleanup-retry exhaustion not durable | WONTFIX | eval/editor sandboxes carry a 1200 s TTL (`sandbox.ts:269,316`) |
| M-9 onCancel disposer discarded | BUG | `oneshot.ts:218-220` — B22 |
| M-10 empty lesson confidence → 400 | FIXED (client) | learner drops empty keys (`worker.py:72`) |
| M-11 held digest never re-qualifiable | BUG | `internal-api.ts:787-792` — B16 |
| M-12 package refusals 502 not 422 | WONTFIX | learner fails the study either way (`worker.py:52-54`) |
| M-12 draft packages no cleanup | FIXED | `retention.ts:73-87` |
| M-15 not test-first; `reproduced` comment; record() dead param; recordRollout throw → 502 | WONTFIX / FIXED | process / cosmetic; `reproduced` now BE-verified (OW2) |

### Task 13 (rollout, admin)
| Item | Class | Evidence / reason |
|---|---|---|
| `rollout.test.ts:929` sets previous to `stable`, so the no-restore guard is untested | BUG (test) | B18 |
| tick stale-parent revert unfenced (wording) | WONTFIX | comment |
| deployment audit names only stable when both dropped | FIXED | `rollout.ts:487` lists both digests |
| isolation+emergency combo | WONTFIX | unreachable |
| New-4 monitoringMissing origin mismatch | FIXED | same origin set in ledger and buckets (`rollout.ts:98,131-133`) |
| revokeItem leaves held releases | WONTFIX | §2 |
| tx nesting silent | WONTFIX | §2 |
| admin fixture digest formula vs seed | WONTFIX | fixture digest is never compared across paths |
| fixture approve requires draft | OWNER | re-approval of a revoked fixture is a product rule (O16) |
| checkTemplate stored unvalidated | WONTFIX | admin-only input; consumed inside the isolated checker |
| `tickErrors` not exposed | WONTFIX | observability only |
| `feedback_down_high` lacks "while the checker passes" | OWNER | documented author's call (O15) |

### Task 14 (qualify.py)
| Item | Class | Evidence / reason |
|---|---|---|
| malformed input types raise instead of hold | BUG | `learner/achl_learner/qualify.py:155-225` — B28 |
| bootstrap's own reason not appended; early returns omit keys | WONTFIX | diagnostics only; decision is `hold` either way |
| `test_no_risk_derived_decision_leaks_out` cannot fail; no test for verified outage w/o BLOCKED_INFRA | WONTFIX | test gaps; path `qualify.py:212-215` holds correctly by reading |
| status `""` → EXTERNAL_UNKNOWN not MISSING_EXTERNAL_STATE | BUG (trivial) | `qualify.py:220` — B29 |

### Task 16 (learner)
| Item | Class | Evidence / reason |
|---|---|---|
| M-4 trigger starvation | FIXED | `worker.py:33-36` |
| M-7 generic PROMPT_WORK | WONTFIX | wording; clean of banned words (`adapter.py:12`) |
| M-9 fcntl_shim unused | FIXED | removed |
| M-11 seq gate needs agg_cost > 0 | WONTFIX | only a re-leased study with a fully cached agg pass skips the optional, budget-gated seq arm (`worker.py:172-173`) |
| proposer.py:167 bare ValueError; gates near-constant; private `_SURFACE_TEXTS` | WONTFIX | cosmetic / design / safe under the harness2 pin |

### Task 17 / 18
| Item | Class | Evidence / reason |
|---|---|---|
| T17 R1-M1 any probe failure shows "ACHL is disabled" | BUG | `web/src/Admin.tsx:65,103` — B25 |
| T17 R1-N1 stale header comment `web/e2e/achl.spec.ts:5` | WONTFIX (comment) — fold into WP-3 |
| T17 M-8 admin-released blocked output has no download path | FIXED | `web/src/VerifiedRun.tsx:35-39` |
| T18 N-1 sweep proxy probe targets 127.0.0.1 | BUG | `scripts/achl-sweep.ts:13-17,26` — B26 |
| T18 N-2 live-loop step 9 name overclaims | BUG (trivial) | `scripts/achl-live-loop.ts:166` — B27 |
| T18 M-2 step 9 cannot check per-request provider mapping | OWNER | needs a proxy per-grant request counter (design) (O17) |

### Note→ handoffs
All Note→ lines were handoffs to later tasks and are closed: catalog stored by sha (`releases.ts:571` `storeFragment`); narrowed tool lists ⊆ ceiling (Task 4); env.json under the secret dir; scan path never in learning stores (`tests/achl/privacy.test.ts`); host packer full workspace, no `./` (`oneshot.ts` snapshot comment); retention keeps stage-window assignments (`retention.ts:40-51`) and no longer deletes evaluations (`retention.ts:14-67`); `reactivateRelease` review gate (`releases.ts:373`); revision recheck before launch (`oneshot.ts:346`); boot wiring of projector/usage/retention (`main.ts:228-243`); packageDraft inherit; GET /files via fetch + blob (web). → FIXED.

## 4. OW1..OW7 deferred / out-of-scope

| Item | Class | Evidence / reason |
|---|---|---|
| OW1 N-4 frozen `Object.prototype` fails some honest strict pages | WONTFIX | fail-closed by design |
| OW1 N-5 `tests/business.rs:206` `std::env::set_var` while other test threads run (UB on glibc) | BUG | B37 |
| OW1 N-6 cancel token not observed in `run_bounded` poll loop | BUG | `rust-lightweight-agent/src/tools/documents.rs:188-234,255,401` — B38 |
| OW1 concurrent `pdf_extract` N × 512 MiB | OWNER | container memory sizing (O20) |
| OW1 form-amplification test costs ~20 s CPU | WONTFIX | test runtime |
| OW1 residual `code.tests` forge | OWNER | §1 |
| OW1 `web.action` vm is not a boundary | OWNER | accepted residual; in-process (O2) |
| OW2 M-5(b) | BUG | B9 |
| OW2 strict operational gate (no tolerance) / no severe-decline early revert | OWNER | thresholds (O7) |
| OW3 orphaned `production` cells | WONTFIX | accepted (FR-MDL-03 fresh baseline), README note |
| OW3 M-1/M-2/M-6 untested | WONTFIX | test gaps only |
| OW4 N-4 SIGPIPE/SIGXFSZ, setpriv `--`, docker-default parity denies | FIXED | a8d831b (`deploy/checker/netns-exec.sh`) |
| OW4 seedLocal normalised URL | FIXED | a8d831b |
| OW4 residual: ACHL sandbox execd reachable by agent uid 1000 | OWNER | README `:284` (O3) |
| OW4 checker container unconfined (isolation extension) | OWNER | accepted trade-off (O4) |
| OW4 step 7 (editor) not exercised; live proofs D0-D3b owner-run | OWNER | e2e infra (O19) |
| OW4 nit `cat` PATH-resolved before drop | WONTFIX | PATH from trusted parent, cwd `/` |
| OW5 M-1 "no network request" covers less than claimed | BUG | `checks.mjs:248` — B30 |
| OW5 M-4 quote not tied to cited clause | BUG | `checks.mjs:1127-1130` — B31 |
| OW5 M-6 one unrelated/oversize/binary input fails the whole legal check | BUG | `checks.mjs:1103-1110` — B32 |
| OW5 N-5 shallow settle pass | BUG | `checks.mjs:273-280` — B35 |
| OW5 `<script type="application/ld+json">` run as JS | BUG | `checks.mjs:255-257` (and `:177-178`) — B33 |
| OW5 `\bsrc` matches `data-src` | BUG | `checks.mjs:1150` — B34 |
| OW5 Node 22 emits no junit `file` → every user code run CODE_REGRESSION | BUG (guard) | `checks.mjs:1061-1078` — B36 |
| OW5 N-9 / N-10 / comment strip | FIXED | a8d831b (`checks.mjs:1066,1074-1076`) |
| OW5 stale local checker images (Node 22) | OWNER | owner rebuild (O5) |
| OW7 N-1 / N-2 / M-1 ranges / M-3 nit | FIXED | `app/env-models.ts:37-47`, `scripts/achl-live-loop.ts:266`, README §12 |
| OW7 `envManaged` not exposed to UI (edit/delete offered, then 409) | BUG | `app/store.ts` `toPublic`, `web/src/Providers.tsx` — B24 |
| OW7 M-4 other seed errors after listen | BUG | B20 |
| OW7 route `remember` outside `applyRoute` tx; "no longer env-managed" line every boot | WONTFIX | crash between = one extra idempotent re-apply; log noise |

## 5. BUG items (detail)

| ID | Sev | File:line | One-line fix | Test that fails today |
|---|---|---|---|---|
| B1 | **Important** (security, config-gated fail-open) | `app/sandbox.ts:224-231` (`splitHostPort`), `:513-532` (`CHECKER_PROBE_SCRIPT`), `app/config.ts:79-81` (`url.hostname` keeps `[…]` for IPv6) | Strip `[`/`]` from the host in `splitHostPort` and in the probe script's `t.slice(0,i)`; reject IPv6 targets for the bash `/dev/tcp` solver probe (`PROBE_SCRIPT`, bash IPv6 support **unverified**) so it fails closed; treat ENOTFOUND on an IP-literal target as `control_failed` (exit 5), not "blocked". | `splitHostPort("[::1]:8080").host === "::1"` (today `"[::1]"`); run `node -e CHECKER_PROBE_SCRIPT "[::1]:<port>"` against a listener on `::1` → expect exit 4 `reachable`, today exit 0 `blocked`. |
| B2 | Minor (security) | `app/achl/files.ts:109,146-147` | Before `MACRO_TYPES.test`: decode a UTF-16 BOM (`FF FE`/`FE FF`) properly, and decode `&#xH;`/`&#D;` char refs (or simply refuse when the text contains `\0` or `&#`). | Upload a .docx whose `[Content_Types].xml` declares `application/vnd.ms-office.&#x76;baProject` (or UTF-16LE with BOM) → expect 4xx `macro_refused`; today accepted. |
| B3 | Minor | `app/proxy.ts:143-153` | In `revoke`: `setTimeout(() => { if (!this.byRun.has(runId)) this.totals.delete(runId); }, 10 * 60_000).unref()`. | Fake timers: `issue`, `record`, `revoke`, advance 10 min → `usage(id).known === false`; today still `true`. |
| B4 | Minor (budget) | `app/achl/budget.ts:107-125` | Move `studyScope` + price lookup inside the `try`; any throw → `charge(db, studyId, kind, null)` fallback (and `failures++` if that also fails). | `DROP TABLE achl_route_price`, then `grants.record(achlStudyGrant, usage)` → expect one `achl_charge_unknown` row; today 0 (the throw is swallowed by `GrantStore.record`). |
| B5 | Minor | `app/achl/bridge-client.ts:197-202,282-288` | Register `abort` as a pending entry (type `abort`, resolved on its error/ack) so `not_running` rejects it, not the first pending rpc; reject an in-progress snapshot only on snapshot-scoped codes (`symlink_refused`, `outside_workspace`, `special_file_refused`, `too_large`, `snapshot_failed`). | With a fake bridge that answers `abort` with `{kind:"error",code:"not_running"}` while a `get_state` is pending → `get_state` must still resolve; today it rejects. |
| B6 | Minor | `bridge-client.ts:182-185` | On an `exit` frame call `failPending(new Error("agent exited"))`. | Fake bridge: pending `get_state`, then an exit frame → promise rejects promptly; today it hangs (until the run's total deadline). |
| B7 | Minor | `bridge-client.ts:316-331` | `close()` calls `this.wake?.()`; `events()` returns when `closed && queue.length === 0`. | Start iterating `events()`, call `close()` → iterator settles within 100 ms; today it never does. |
| B8 | Minor | `bridge-client.ts:91-97,118-131` | In the `auth_ok` branch: `if (this.closed) { sock.destroy(); return fail(); }`; in `reconnect` re-check `closed` after `open()` resolves. | `close()` during a reconnect whose auth completes later → socket destroyed (server sees close); today it stays open. |
| B9 | Minor | `app/achl/rollout.ts:86-114` (`receipted`) feeding `:163` | Count a receipt in `receipted` only when its outbox row is processed (`JOIN achl_outbox o … o.processed_at IS NOT NULL`, or none exists); pending ≠ missing. | Stage at 169 h, gates otherwise met, one verified receipt with an unprocessed outbox row → `tick` must not suspend with `MONITORING_MISSING_7D`; today it does. |
| B10 | Minor | `app/achl/projector.ts:133-137` | Do not increment `attempts` when the error matches `/locked|busy/i`. | Test db with `PRAGMA busy_timeout=0`, second connection holds `BEGIN IMMEDIATE`, call `drain` 3× → row still unprocessed and no `PROJECTION_FAILED_GAP`; today it becomes a gap. |
| B11 | Minor (contract-facing) | `app/achl/receipt.ts:108-113` | `if (!Number.isInteger(e.generation)) return "INVALID_GENERATION";` before the `<` comparison (same for epoch). Check the Rust lifecycle fixture first. | Ledger lease gen 2, event gen 1.5 → expect `INVALID_GENERATION`; today `STALE_GENERATION`. |
| B12 | Minor | `app/achl/triggers.ts:173` | `Object.hasOwn(THRESHOLDS, dep.p)` instead of `dep.p in THRESHOLDS`. | Deployment `threshold_profile='constructor'` → `admitStudy` must fall back to `ctx.profile`; today it reads `THRESHOLDS.constructor`. |
| B13 | Minor | `app/achl/internal-api.ts:389-392` | Before re-leasing a lapsed study: `if (cellInCanary(db, SEED_SCOPE, t.cell)) throw new ApiError(409, "CELL_IN_CANARY")`. | Lease, lapse the lease, put a candidate on the cell, `POST /studies` → 409; today 200 with the old study id. |
| B14 | Minor | `internal-api.ts:429-436` | Run `touch(id)` when `b.heartbeat !== undefined` before the `status === s.status` early return. | `PATCH {status:"leased", heartbeat:true}` on a leased study → lease expiry moves forward; today unchanged. |
| B15 | Minor | `internal-api.ts:809-819` | Call `note("not_found" / "payload_too_large" / "invalid_json", [])` in the 404 and error handlers (authenticated requests only). | Authenticated `GET /internal/achl/nope` → one new `achl_audit` row; today none. |
| B16 | Minor | `internal-api.ts:787-792` | Allow `rel.status === "held"` to move to the new decision status (spec §4.3 Held → Evaluating on new evidence); admission still re-checks `servableContent`. | Candidate held for missing evaluation, then re-posted with an eligible evaluation → status `candidate`; today stays `held`. |
| B17 | Minor (test flake) | `tests/achl/internal-api.test.ts:689-705` (+ `internal-api.ts:496`) | Expose the per-study `inflight` map (e.g. `app.locals.achlInflight`) and replace the 50 ms sleep with `await vi.waitFor(() => expect(inflight.get(id)).toBe(2))`. | Flaky today (fails when the second request takes > 50 ms); deterministic after. |
| B18 | Minor (test) | `tests/achl/rollout.test.ts:929` | Drop the UPDATE that sets the previous release to `stable`; keep it `retired` so removing the `!s.scopeRevoked` guard fails the test. | Mutation: delete the guard in `applySafety` → test must fail; today it still passes. |
| B19 | Minor | `app/achl/db.ts:159-184` | Wrap everything after `new DatabaseSync(path)` in `try { … } catch (e) { db.close(); throw e; }`. | DB file with `CREATE VIEW achl_route AS SELECT 1 AS x`; `vi.spyOn(DatabaseSync.prototype, "close")`; `openAchlDb` throws → `close` called once; today 0. |
| B20 | Minor | `app/main.ts:169-251` | Open ACHL db and run seeds before `app.listen`; wrap the body after `new ProviderStore` in try/catch that closes servers, `lifecycle.dispose()`, `achlDb?.close()`, `store.close()` and rethrows. | Make `seedBaselineReleases` throw (bad `rootDir`/`vi.mock`), call `startServers` → throws, and the mgmt port can be bound again immediately; today it stays bound. |
| B21 | Minor | `app/achl/oneshot.ts:486-498` | Decode first (binary → `omitted++`, `continue`); on cap overflow `omitted++; continue` instead of `break`. | Fixture run producing `a.bin` (2 MiB binary) and `b.txt` → `deliverables` = `{b.txt}`, `omittedDeliverables` = 1; today `{}` and 0. |
| B22 | Minor | `oneshot.ts:218-220,231` | Keep the disposer from `onCancel` and call it in `shutdown()`. | Create OneShot, `shutdown()`, `cancelHolder()` → the old instance's `stop` is not called (spy); today it is. |
| B23 | Minor (test) | `tests/achl/db.test.ts:92-99` | `child.once("exit", (c) => reject(new Error(`holder exited ${c}`)))`. | Spawn the helper with a bad path → promise rejects; today hangs to the test timeout. |
| B24 | Minor (UX) | `app/store.ts` (`toPublic`), `web/src/Providers.tsx` | Add `envManaged: boolean` to the public provider; hide/disable edit and delete for env-managed rows. | `GET /api/providers` includes `envManaged: true` for an env-seeded provider; today the field is absent. |
| B25 | Minor | `web/src/Admin.tsx:65,103` | Keep the probe error code; show "ACHL is disabled" only for `achl_disabled`, otherwise "ACHL state unknown (<code>): this view is read-only". | Web unit: `listTemplates` rejects with 401 → notice does not say "disabled". |
| B26 | Minor | `scripts/achl-sweep.ts:13-17,26` | `answers(port, host = "127.0.0.1")`; call `answers(settings.proxyPort, settings.proxyHost)`. | Listener on a non-loopback `proxyHost` only → `main()` returns 1 `app_running`; today 0 path continues. |
| B27 | Minor (wording) | `scripts/achl-live-loop.ts:166` (+ `docs/achl-ac-map.md` step 9 row) | Rename step 9 to "every loop run names a registered provider; study spend is metered". | n/a (string; assert the step name in `tests/achl/live-loop.test.ts` if desired). |
| B28 | Minor | `learner/achl_learner/qualify.py:155-225` | Validate shapes up front (`policy` dict, `externalHistory` list of dicts, `internal` dict, numeric `retryCount`/`retryLimit`) → `_hold(["INVALID_INPUT"])` / `policyValid False`. | `decide_evidence({"policy": "x"})` → `decision == "hold"`; today `AttributeError`. |
| B29 | Minor (trivial) | `qualify.py:220` | `elif not status:` instead of `elif status is None:`. | `externalHistory=[{"status": ""}]` → `MISSING_EXTERNAL_STATE`; today `EXTERNAL_UNKNOWN`. |
| B30 | Minor | `rust-lightweight-agent/benchmarks/achl/checks.mjs:248` | Extend the network scan to `srcset|poster|ping|background|formaction` on any tag, `<base href>`, SVG `href`/`xlink:href`, CSS `url(` and `import(` with a scheme or `//` (or narrow the limitation wording). | Page with `<img srcset="https://x/a.png 1x">` → web.load fail; today pass. |
| B31 | Minor | `checks.mjs:1127-1130` | Search the quote only between the matched `Clause <x>` heading and the next `Clause ` heading. | Quote from Clause 2 cited as Clause 1 → fail `LEGAL_SOURCE`; today pass. |
| B32 | Minor | `checks.mjs:1103-1110` | Read only cited inputs, lazily; an unreadable cited input fails that citation; uncited inputs are ignored. | Unrelated 3 MB input next to a valid cited one → pass; today fail "input file unreadable". |
| B33 | Minor | `checks.mjs:255-257` (web.load) and `:177-178` (web.action) | Skip `<script>` whose `type` is set and is not a JS MIME or `module`. | Page with `<script type="application/ld+json">{"a":1}</script>` → web.load pass; today fail. |
| B34 | Minor | `checks.mjs:1150` | Match `(?:^|\s)src\s*=` instead of `\bsrc`. | `<script data-src="lazy" src="a.js">` with a local `a.js` → inlined, pass; today "script source missing". |
| B35 | Minor | `checks.mjs:273-280` | Call `run("__idle()")` again inside the first `setImmediate` before `done`. | Page whose promise job registers a timer that throws → fail; today pass. |
| B36 | Minor (guard) | `checks.mjs:1061-1078` | If the junit XML has testcases but none carries `file=`, return `unavailable` (Node < 24) instead of counting 0. | Feed a Node-22-style junit (no `file` attr) → `unavailable`; today `fail CODE_REGRESSION`. |
| B37 | Minor (test UB) | `rust-lightweight-agent/tests/business.rs:206` (+ `src/tools/documents.rs` exe lookup) | Replace `set_var("ACHL_PDF_EXE")` with a `#[cfg(debug_assertions)]` `OnceLock<PathBuf>` override in documents.rs that the test sets once; no env mutation. | Not deterministic (UB); `cargo test` under `-Zsanitizer=thread` or a grep guard `!contains("set_var")`. |
| B38 | Minor | `rust-lightweight-agent/src/tools/documents.rs:188-234,255,401` | Thread `cancel: &CancellationToken` into `pdf_text_sandboxed` → `run_bounded`; poll `cancel.is_cancelled()` in the loop and kill the child. | Unit next to `documents.rs:566`: `run_bounded(sh("sleep 30"), …, cancelled_token)` returns within 200 ms; today waits for the 300 ms wall / 30 s default. |
| B39 | Minor | `app/achl/routes-policy.ts:61-62` | Use `nonNeg(input.billedCostUsd) ? input.billedCostUsd : null` on the fault path (move `nonNeg` above `judgeRoute`). | `judgeRoute({profile, fault:"route_drift", billedCostUsd:-1}).observedCounters.billedCostUsd === null`; today `-1` (also NaN/Infinity). |

## 6. Work packages (disjoint file sets; one new test file per package)

Ordered by severity. Each package adds its own new test file (`tests/achl/defects-wpN.test.ts`) instead of extending shared test files, except where a listed test file belongs to that package only.

### WP-1 — security & metering hardening (sonnet) — top severity Important
Files: `app/sandbox.ts`, `app/config.ts` (only if the bracket strip is done at source), `app/achl/files.ts`, `app/proxy.ts`, `app/achl/budget.ts`, `app/achl/routes-policy.ts`, `app/achl/bridge-client.ts`, new `tests/achl/defects-wp1.test.ts`.
Items: B1 (Important), B2, B3, B4, B39, B5, B6, B7, B8 — 9 items.

### WP-2 — learning-loop correctness (sonnet) — top severity Minor (rollout/receipt semantics, contract-facing)
Files: `app/achl/rollout.ts`, `app/achl/projector.ts`, `app/achl/receipt.ts`, `app/achl/triggers.ts`, `app/achl/internal-api.ts`, `tests/achl/internal-api.test.ts`, `tests/achl/rollout.test.ts`, new `tests/achl/defects-wp2.test.ts`.
Items: B9, B10, B11 (verify against `rust-lightweight-agent/tests/fixtures/achl/lifecycle.json` first; drop if the fixture expects STALE), B12, B13, B14, B15, B16, B17, B18; plus the stale comment `rollout.ts:32` — 10 items.

### WP-3 — check-integrity in checks.mjs + Rust pdf (sonnet) — top severity Minor
Files: `rust-lightweight-agent/benchmarks/achl/checks.mjs`, `rust-lightweight-agent/benchmarks/achl/checks.test.mjs`, `rust-lightweight-agent/src/tools/documents.rs`, `rust-lightweight-agent/tests/business.rs`.
Items: B30, B31, B32, B33, B34, B35, B36, B37, B38 — 9 items.
Note: these are owner-pinned files; the owner authorized OW1/OW5 edits — confirm that authorization covers this wave. Checker image must be rebuilt afterwards (owner).

### WP-4 — boot lifecycle, one-shot, UI, scripts, learner (haiku) — top severity Minor
Files: `app/achl/db.ts`, `app/main.ts`, `app/achl/oneshot.ts`, `app/store.ts`, `web/src/Admin.tsx`, `web/src/Providers.tsx`, new `web/src/admin-notice.test.ts`, `scripts/achl-sweep.ts`, `scripts/achl-live-loop.ts`, `docs/achl-ac-map.md` (step 9 row + stale counts), `web/e2e/achl.spec.ts` (header comment only), `tests/achl/db.test.ts`, `learner/achl_learner/qualify.py`, `learner/tests/test_qualify.py`, new `tests/achl/defects-wp4.test.ts`.
Items: B19, B20, B21, B22, B23, B24, B25, B26, B27, B28, B29 — 11 items. (B20 reorders `startServers`; escalate to sonnet if it touches more than the listen/cleanup order.)

Disjointness check: no file appears in two packages (`app/achl/oneshot.ts` only in WP-4; `internal-api.ts` only in WP-2; `proxy.ts`/`budget.ts` only in WP-1; `checks.mjs` only in WP-3).

## 7. OWNER items

- O1 OW1 residual: `code.tests` verdict is self-reported by the process running the deliverable; no channel can be made unforgeable (§1).
- O2 `web.action` vm is not a security boundary (in-process residual; mitigated by permission model + no-egress sandbox).
- O3 ACHL solver sandbox: execd and the bridge run as the agent's uid 1000, so `/achl` and the bridge token are not a boundary against the agent in its own run (README `:284`); needs an execd auth option in the runtime.
- O4 Checker container runs without seccomp/apparmor confinement (isolation extension) — accepted trade-off.
- O5 Rebuild local checker images on Node 24 (stale Node 22 images make every user code run fail CODE_REGRESSION).
- O6 Stable-arm `absent` does not freeze expansion (FR-REL-05 "same rules for stable"); freezing would stall high-traffic canaries.
- O7 Strict operational gate with no tolerance (low-traffic canaries hold/revert on one interruption) and no severe-decline early revert below `min.runs`: thresholds.
- O8 `erase(study)` deletes unreconciled unknown charges: privacy erasure vs. budget accounting precedence.
- O9 FR-DAT-02 first-code bounded counter is not projected (receipt stores it; counter location undecided).
- O10 `learning_slot`, `achl_check_code`, `achl_meta` have no scope column (single-scope design).
- O11 Dropping an item/lesson ref classifies as R0 `context_bounds` (stricter class?).
- O12 PII context words shared across rule types (double labels).
- O13 package-lock `integrity` sha512 hashes are `secret_blocked` (usability vs fail-closed).
- O14 `.npmrc` `_authToken` without `npm_` prefix is not detected (NpmDetector not in the spec list).
- O15 `feedback_down_high` omits the spec's "while the checker passes" clause (author's call).
- O16 Fixture approve requires `draft` (no re-approval of a revoked fixture).
- O17 Live-loop step 9 cannot prove per-request provider mapping without a proxy per-grant counter.
- O18 Pin image digests / apt / pip versions (checker, bench) — supply-chain policy.
- O19 Owner-run live proofs: editor step 7, checker-live D0-D3b, `--live-sandbox --model` e2e.
- O20 Concurrent `pdf_extract` children can use N × 512 MiB; size the container memory limit.
- O21 Bridge python suite and Q-1 live verifications run only in images / live stack (infra).
- O22 Owner commit 3beae1f Rust compile caveat (`docs/achl-ac-map.md:120`) — owner tree.

## 8. Counts

- FIXED: 43 table rows (some rows bundle several sub-items) · BUG: 39 unique (B1–B39; Important 1, Minor 38) · OWNER: 22 unique (O1–O22) · WONTFIX: 77 table rows
- Packages: WP-1 9 (Important, sonnet), WP-2 10 (Minor, sonnet), WP-3 9 (Minor, sonnet), WP-4 11 (Minor, haiku).
