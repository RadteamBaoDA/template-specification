# Adaptive runtime map

## Request lifecycle

| Module | Ownership |
| --- | --- |
| [adaptive.rs](../src/adaptive.rs) | Load bounded, versioned catalogs and profiles. Verify pins. Apply workflow guidance and artifact contracts. |
| [analysis](../src/adaptive/analysis.rs) | Local intent, domain signals, capabilities and model profile. |
| [semantic_analysis](../src/adaptive/semantic_analysis.rs) | Validate tool-free hybrid proposals against the catalog and available capabilities. |
| [task_spec](../src/adaptive/task_spec.rs) | Public task description and private execution contract. |
| [planner](../src/adaptive/planner.rs) | Freeze required observations, optional reviewer and additive verification programs before solving. |
| [composition](../src/adaptive/composition.rs) | Compose secondary guidance and select visible tools under the primary contract. |
| [policy](../src/adaptive/policy.rs) | Task-specific tool preferences. |
| [response](../src/adaptive/response.rs) | Strict output shape and checked integer results. |
| [activity](../src/adaptive/activity.rs) | Run state, progress, milestones, source binding and counters. |
| [semantic](../src/adaptive/semantic.rs) | Auxiliary model calls, cancellation and usage. Re-exports TaskSpec, Options and Metrics for compatibility. |
| [refinement](../src/adaptive/refinement.rs) | Parallel and sequential repair orchestration, shared limits and usage accounting. |

## Verification

| Module | Ownership |
| --- | --- |
| [verification.rs](../src/verification.rs) | Existing artifact checks and change boundaries. |
| [evidence](../src/verification/evidence.rs) | Input path recognition, source digests, page and sheet coverage, bounded partitions and structured documents. |
| [claims](../src/verification/claims.rs) | Segment claims and match excerpts, polarity, exceptions and actors. |
| [numeric](../src/verification/numeric.rs) | Decimal quantities, scale, units and arithmetic. |
| [temporal](../src/verification/temporal.rs) | ISO calendar dates and quarter ordering. |
| [consistency](../src/verification/consistency.rs) | Index labelled facts by field, observation, line and effective date. Detect conflicts across batches. |
| [rules](../src/verification/rules.rs) | Pure operation graph, typed checks, explicit version links and assertion results. |
| [coverage](../src/verification/coverage.rs) | Validate verdict identity, merge partitions and require claim-to-requirement links. |
| [semantic](../src/verification/semantic.rs) | Coordinate local checks and optional review. |
| [repair](../src/verification/repair.rs) | Limit repairable failures, locate the affected artifact and construct hints. |

[Harness](../src/harness.rs) owns tool authorization, the run loop and final success. Source tools run sequentially when their snapshots are required. Observations are accepted only after successful unmodified calls. Rule graphs operate on these observations. A model verdict cannot reverse a local failure.

## Standalone extensions

All new calls are opt-in. Example using model IDs on the same endpoint.

~~~powershell
cargo build --locked --features documents
.\target\debug\rust-lightweight-agent.exe run --api-url http://127.0.0.1:1234/v1 --model solver --adaptive auto --task-analysis llm --analyzer-model router --document-analysis required --semantic-verification required --reviewer-model critic --adversarial-model challenger --max-verification-calls 6 --max-candidates 2 --refinement parallel --refinement-scope readonly --tools read,calculator --format jsonl "Read sales.csv and return JSON total."
~~~

| Phase | Implementation and invariant |
| --- | --- |
| 33–35 | [Document analysis](../src/adaptive/document_analysis.rs), [inspector](../src/documents/inspector.rs) and [representation](../src/documents/representation.rs). Strict llm mode rejects an invalid proposal. The solver discovers files with authorized tools. Classification uses successful observations before the next solver call. Each sample includes a stable index, origin and at most 1,800 bytes. Roles need an exact quote and cannot grant access. |
| 36–38 | [Renderer](../src/documents/renderer.rs), [Vision](../src/documents/vision.rs), [charts](../src/documents/charts.rs), [spreadsheet](../src/documents/spreadsheet.rs). Vision points distinguish printed, estimated and unclear values. |
| 39–42 | [Dynamic plan](../src/verification/dynamic_plan.rs), [review](../src/verification/semantic.rs), [challenge](../src/verification/adversarial.rs), [adjudication](../src/verification/adjudication.rs). Classification can add checks tied to named observations. Each pass has a fresh context. A failure blocks completion. |
| 43–45 | [Candidate loop](../src/execution/candidate.rs), [snapshot](../src/execution/workspace.rs), [parallel execution](../src/execution/parallel.rs), [ranking](../src/execution/ranking.rs) and [promotion](../src/execution/promotion.rs). At most three private tool steps per candidate. A rejected branch cannot write to the workspace. |
| 46–47 | [Options](../src/adaptive/options.rs), [metrics](../src/adaptive/metrics.rs), [harness tests](../tests/harness_e2e.rs) and [worker tests](../tests/business.rs). Set the image ID before testing Docker. |

With an adversary allow two calls per batch and partition per attempt. The challenge receives no previous verdicts. A model sharing weights with the solver may repeat its errors. Local review never grants an independent business score.

## Isolated workers

Build on a trusted host running local Linux containers. Never mount a host Docker socket into an untrusted agent sandbox.

~~~powershell
Get-Content Dockerfile.documents | docker build -t rust-agent-documents:local -
$env:RLA_DOCUMENT_IMAGE = docker image inspect rust-agent-documents:local --format '{{.Id}}'
$workerId = $env:RLA_DOCUMENT_IMAGE.Replace('sha256:', '')
~~~

* Add --tools document_inspect,vision_extract,vision_analyze,chart_extract and --vision-model eyes for page OCR and charts. PNG/JPEG are passed directly. PDF and Office use the isolated renderer. Read pages in order starting at 1. A partial sequence blocks required coverage. Use document_render for raw images with a multimodal solver. Only successful extracted text can enter the evidence index. Prefer native data when available.
* Add spreadsheet_recalculate or spreadsheet_validate to --tools. Both use a disposable workbook copy and return computed cells, original formula caches and consistency. External links, active content and unresolved results may prevent conversion. LibreOffice may differ from Excel. Review every sheet.
* --refinement-scope readonly exposes evidence_read and an enabled calculator. --refinement-scope isolated also permits one proposed replacement for an existing declared repairable draft. Add --candidate-image $workerId to allow Python in a fresh worker per step. Only bounded UTF-8 scratch files are replayed within one branch. No workspace mounts or network access.
* Candidate selection is local. Structural and rule failures exclude a branch. Prefer more passing rules and higher exact claim coverage, then lower tool and token usage. Exact matches alone cannot grant acceptance. Only the selected result undergoes full final review. A write proposal must pass artifact checks and normal host authorization. Semantic failure after the host write leaves an incomplete draft.
* --max-candidate-tokens and --max-task-cost split remaining allowances evenly across branches. Accounting includes discarded requests. A provider can exceed its allowance while a call is in flight. Set provider-side hard spending limits. A task cost limit requires trustworthy pricing or receipts. Auxiliary token budgets conservatively count image base64 bytes.
* Classification and vision have separate caps of 16 calls each and share auxiliary limits. The source index holds up to 16 observations plus the task. Docker must be installed at the CLI path in [sandbox.rs](../src/execution/sandbox.rs).

## Verification commands

Run from the Rust project with PowerShell.

```powershell
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path
cargo test --locked --all-features --no-fail-fast -- --test-threads=4
cargo check --locked --no-default-features
python -B -m unittest discover -s benchmarks/adaptive
cargo build --locked --all-features
python -B benchmarks/adaptive/calibrate.py --binary target/debug/rust-lightweight-agent.exe --output "$env:TEMP/business-calibration.json"
```

The five example workflows use synthetic inputs. The mutation tests change or remove individual fields. A passing result establishes behavior for those inputs only. Use separate holdouts and a grader with independent authority for qualification.
