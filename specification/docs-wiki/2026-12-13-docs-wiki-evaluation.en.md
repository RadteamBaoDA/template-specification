# Generation and retrieval evaluation

| Field | Value |
|---|---|
| Document ID | SPEC-DWIKI-001-EVAL |
| Version | 1.0 (draft) |
| Date | 2026-12-13 |
| Audience | Product, engineering, QA and implementation agents |
| Language | English, normative |
| Status | Proposed companion to [SPEC-DWIKI-001 v1.7](2026-12-08-docs-wiki-design.en.md) |
| Change note | Initial portable contract and acceptance criteria. |

## 0. Conventions

RFC 2119 and the parent §0 apply. Requirement and AC identifiers share the parent namespace. New defaults are **(author's call)**. Reference implementations are informative.

## 1. Scope and fixtures

**FR-EVAL-01.** Freeze a versioned, licensed or synthetic corpus before tuning. Keep acceptance examples separate from tuning. Record source checksums, permissions, revision sequence, time zone, locales, parser and chunk manifests. For each fixture assign stable expected facts, acceptable evidence sets, opposing facts, critical cells, required entities, forbidden merges, expected access and reader questions. Two reviewers independently label critical cases, adjudicate disagreement and retain both original labels. A model judge may prioritize review but cannot certify its own output.

| Slice | Required coverage |
|---|---|
| 10–20 related documents | Overview, terminology, duplicate pages and structure |
| 50 mixed documents | PDF, word processing, spreadsheet, slides, HTML, Markdown and OCR |
| 200 documents | Two-level outline, grouping, routing and malformed partition recovery |
| 1,000+ documents | Cold build, incremental cost, restart and concurrency. Repeat at 10,000 for P4 |
| Versioned sources | Effective dates, same-authority contradictions, replacement and removal |
| Structured content | Merged headers, repeated rows, signed values, percentages, currencies and scanned cells |
| Vietnamese, English and Chinese | Cross-language names, negation, locale-sensitive dates and numbers |
| Mixed permissions | Private folders, disjoint groups, revocation, role changes and cross-tenant requests |

Slices may overlap. Report each separately. Include at least 100 annotated facts, 30 critical facts, 20 ambiguous identity pairs, 10 conflicts and 50 scripted questions across the quality corpus **(author's call)**. Evaluate every critical fixture and every forbidden disclosure. Predeclare the sample and seed for remaining claims.

## 2. Reproducible execution

**FR-EVAL-02.** Compare stock WeKnora 71c32af92, stock RAGFlow 62210c651 and the proposed target at recorded revisions. Report each separately. Use identical source bytes, access scenarios, questions and model settings where possible. Record differences in parsing, models, generation parameters, costs and unsupported features. Mark unavailable measurements unverified. Never infer paragraph precision from page references or combine incompatible denominators.

Run cold generation, unchanged replay, single edit, A → B → A, reparse with new physical IDs, deletion, access change and failed restart. Repeat model-dependent quality runs three times with recorded seeds where supported. Record output hashes, evidence traces, model calls, tokens, cache hits per eligible lookup, costs by stage, wall time, queue lag and recovery. Keep sensitive source text out of telemetry.

## 3. Quality gates

**FR-EVAL-03.** Evaluate published content and record rejected, omitted and withheld items separately. Count a missing required fact as uncovered even when a page was withheld. For each ratio record numerator and denominator. Zero denominator means unmeasured and requires a test fixture before release. Apply thresholds to each run and relevant language slice. Report worst run and aggregate separately. These are proposed release thresholds **(author's call)**, with no measured result implied.

| Measure | Computation | Gate |
|---|---|---|
| Citation validity | Live authorized correctly bound citations / all displayed citations | 100% |
| Semantic citation precision | Claim–evidence set pairs entailed by that complete set / all cited pairs | ≥95% |
| Faithfulness | Supported atomic factual statements / all audited factual statements including uncited ones | ≥95% |
| Critical errors | Unsupported or contradicted critical facts | 0 |
| Key fact coverage | Correctly covered distinct required facts / gold required facts | ≥90% |
| Entity recall | Correctly represented important identities / gold important identities | ≥90% |
| Merge precision | True same-identity pairs / all merged pairs | ≥98% and zero forbidden merges |
| Conflict recall | Correctly flagged unresolved conflicts / gold unresolved conflicts | ≥90% |
| Duplicate pages | Redundant pages beyond one owner per adjudicated group / published substantive pages | ≤5% |
| Broken links | Unresolved or incorrect internal links / tested internal links | ≤1% |
| Critical table preservation | Correct required cells with row, header and unit / required critical cells | 100% |
| Readability | Mean independent reviewer score from 1 (unusable), 3 (requires editing), 5 (clear and independently usable) | ≥4/5 |
| Structural health | Parent FR-LINT-01 score | ≥80 |

**FR-EVAL-04.** Any unauthorized or deleted-source disclosure, locked overwrite, draft exposure, stale acknowledgment resurrecting a page, lost approved human edit or nonzero MAP calls on unchanged effective input fails the run. Test reader, search, graph, agent, export, replay and source download. Verify access while sync is unavailable and after recovery. Test negative cases with literal canaries and paraphrase review.

**FR-EVAL-05.** On the same frozen questions compare the host with wiki retrieval disabled and enabled. Hold caller, model, prompt, source snapshot, retrieved token budget and time fixed. Score correct supported answers, unsupported assertions, source citation precision, refusal on unanswerable questions and successful navigation to the gold source. Require zero critical errors, source citation precision ≥95%, unsupported assertion rate ≤5%, navigation success ≥90% and no decline in supported-answer or correct-refusal rates on matched questions. Report per-question wins and regressions. Claim improvement only for measured positive differences. A missing baseline blocks the retrieval release claim.

**FR-EVAL-06.** Before P4 freeze target cost and latency limits with the product owner. Report p50 and p95 duration, peak concurrency, input and output tokens, currency and unit prices, cost per changed document and page, index lag and retry count. Unknown prices remain unknown. Compare paragraph and page citations for cost only where semantic granularity differs. A missing limit leaves the associated operational gate pending.

## 4. Release record and ownership

P0 owns baseline and frozen inputs. P1 runs safety cases. P2 runs generation quality. P3 runs retrieval and agent comparisons. P4 runs load and restoration. Use parent AC-76..78 and retain the following record per build.

| Field | Required evidence |
|---|---|
| Identity | Run, revision, engine, corpus digest, configuration, reviewer and timestamp |
| Result | Metric, slice, numerator, denominator, threshold, observed value and pass, fail or unverified |
| Failure | Fixture, expected and observed behavior, restricted evidence reference, corrective owner and rerun |
| Release | Enabled capability, outstanding gates, owner decision and rollback criteria |

Reuse existing observability and test infrastructure. New work is the labeled oracle and comparison report. Unavailable reference engines limit comparative claims. Missing required target tests block the affected capability. No benchmark has been executed by this document. See the parent §15 and §19 for delivery constraints.
