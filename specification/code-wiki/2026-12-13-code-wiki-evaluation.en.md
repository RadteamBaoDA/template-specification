# Companion — Code Wiki Evaluation and Pilot Acceptance

| Field | Value |
|---|---|
| Document ID | SPEC-CWIKI-001-EVAL |
| Version | 1.2 |
| Date | 2026-12-13 |
| Audience | Product owner, implementation engineers, QA, pilot reviewers and operators |
| Language | English, normative on conflict with a translation |
| Status | Draft for owner review |
| Change note | 1.2 (2026-12-13). Add evaluator architecture, job sequence, data boundaries and L2 diagnostics in §§2.1–2.3. 1.1 (2026-12-13). Appendices A and B add diagnostic examples, retrieval metrics, implementation algorithms and verified MIT references (FR-EVAL-43, AC-224..226). 1.0 (2026-12-13). First standalone evaluation contract covering L0–L3, calibration, release evidence, regression comparisons and transfer from the experiment. |
| Parent | [SPEC-CWIKI-001 v1.8](2026-12-09-code-wiki-design.en.md), especially §§9–16, 18–20 and Appendix B |
| Companions | [SP v1.5](2026-12-09-code-wiki-skill-packs.en.md), [GA v1.6](2026-12-09-code-wiki-generation-algorithms.en.md), [FA v1.6](2026-12-09-code-wiki-functional-algorithms.en.md) |

## 0. Conventions and ownership

MUST, MUST NOT, SHOULD and MAY have their RFC 2119 meanings. The parent wins on conflict. FR-EVAL-01..05 and FR-EVAL-10..16 remain in §14 of the parent. This companion continues the requirement and acceptance-test namespaces. All additional design choices below are **(author's call)** pending review. Counts are integers. Ratios use [0, 1]. Compare unrounded values and round only for display.

## 1. Purpose and scope

A reviewer must be able to answer four questions for each published repository and profile. Are the source links usable and the required facts covered? Which claims have evidence? Can a reader answer representative questions from the wiki alone? What important behavior did the automation miss?

The evaluator covers `wiki@1` and `functional@1`, both depths and every configured language. It consumes generation output and independently collected evidence. It does not implement generation, change Source or Graph, or introduce a separate queue or search service.

| ID | Anti-requirement |
|---|---|
| AR-EVAL-01 | A valid link, a nearby identifier, a successful task or a passing regression suite MUST NOT count as a supported claim. |
| AR-EVAL-02 | GA check 41 is a writer-side cleanup step. Its votes, corrected text and scores MUST NOT serve as independent L1 verdicts or calibration labels. |
| AR-EVAL-03 | A failed, disabled, empty or incomplete measurement MUST NOT become a perfect score or silently disappear from a pilot decision. |
| AR-EVAL-04 | Never give the L2 answering model expected answers, hidden facts, code retrieval, judge tools or prior answers. Never use a held-out pilot answer as writer guidance. |

## 2. Execution and identity

- FR-EVAL-17. Freeze a manifest at admission with workspace, run, repo, snapshot, graph version, pack and profile versions, depth, language, settings version, redaction version, prompt and rule revisions, model identities, context limits and evaluation configuration. Store the page key, content hash and attempt on every page result. Use the publication's actual profile run when its sibling was generated separately. A regenerated page invalidates earlier verdicts for that content.
- FR-EVAL-18. Use the existing job chain. Each step reads the immutable inputs named below. A retry MUST replace the same result or resume missing units. A late result from an old attempt cannot overwrite a newer one.

| Stage | Owner and input | Output and boundary |
|---|---|---|
| S9 | Generation validator, including optional GA check 41 | Candidate after cleanup, typed source ranges, writer allowed labels by call, generated-part IDs, issues and pre-clean counts |
| S9b | `page.write` before publish | L0 page findings, sampled L1 and at most one optional regeneration. Bind final verdicts to the final candidate hash. |
| S10 | `repo.publish` | Publish the selected page set and indexes through FR-PUB-04. No evaluation task advances the publication pointer. |
| S11 | `repo.evaluate` after publish | L0 repository coverage and L2 on the pinned publication. A later publish must not redirect an in-flight probe. |
| Finalize and review | `run.finalize`, then authorized reviewers | Versioned report with current evaluation status, append-only review history and a reproducible pilot decision |

- FR-EVAL-19. Layer states are `pending`, `complete`, `partial`, `failed`, `disabled` and `not_applicable`. Track calibration separately. A zero denominator yields JSON `null` with a reason. Only a genuinely empty eligible population established by successful extraction can make an individual check not applicable. An unsupported extractor, missing expected pack or missing index is a gap. A repository with no measurable checks cannot pass pilot acceptance.
- FR-EVAL-20. Record scheduled, completed, failed, skipped and excluded units by reason. Keep raw, repaired and final results distinct. A failed generation placeholder remains in the page inventory and contributes no coverage. Mark gaps affecting required measurements as incomplete. A post-publish evaluation failure leaves the published version readable with the failure visible.

### 2.1 Evaluator architecture

The Code Wiki Evaluator is a set of steps in the existing workers. Solid arrows carry run data or decisions. Dotted arrows show optional offline integration or an algorithm reference. The four layers contribute different evidence to the same report. Their position in this diagram does not imply concurrent execution.

```mermaid
flowchart TD
    W["Generated wiki and citation bindings"] --> E["Code Wiki Evaluator"]
    M["Frozen run manifest"] --> E
    E -->|Every page and repo| L0["L0 · Structural checks"]
    E -->|Selected pages| L1["L1 · Claim verification"]
    E -->|Published index| L2["L2 · QA probes"]
    E -->|Pilot review set| L3["L3 · Golden facts and review"]

    F["Pinned graph and facts"] -->|Eligible keys and ranges| L0
    F -->|Structural decisions| L1
    J["Calibrated judge"] -->|Votes on unresolved claims| L1
    F -->|Probe templates and answer keys| L2
    H["Authorized reviewers"] -->|Proof and ratings| L3

    L0 --> R["Versioned evaluation report"]
    L1 --> R
    L2 --> R
    L3 --> R
    R --> G{"Pilot quality gate"}
    G -->|Threshold missed| X["Fail"]
    G -->|Evidence missing only| Y["Incomplete"]
    G -->|All gates demonstrated| Z["Pass"]

    P["Promptfoo"] -.->|Optional offline cases| E
    I["LlamaIndex metrics"] -.->|Retrieval formulas| L2
```

| Block | Runs in | Input and ownership | Result consumed downstream |
|---|---|---|---|
| Generated wiki and manifest | Admission, planning and S9 | Admission pins versions. Planning fixes the sample. The writer attaches allowed ranges by call and fact IDs by generated part. | Evaluation reads the cleaned candidate, its hash and the manifest. Earlier drafts remain available for regression analysis. |
| Graph and facts | Existing fact store | The evaluator reads the same snapshot and graph version used for generation. | L0 receives eligible keys, L1 receives scoped facts and L2 prepares questions and private answer keys. The L2 answerer has no access to this store. |
| L0 | S9b and S11 | Page checks inspect rendered links. Repository checks join eligible facts to visible items in published pages. | Page findings, per-check denominators, missing keys and repository warnings (§3). |
| L1 and judge | S9b | Code resolves decisive structural claims. The judge receives one remaining claim and its redacted ranges. Calibration determines whether the results can trigger actions. | Votes, verdicts, page score, badge eligibility and optional repair decision (§4). |
| L2 | S11 | The probe runner retrieves the published sections. Only the scorer receives the expected answer. | Per-probe retrieval trace, typed answer result and aggregate accuracy (§5 and Appendix A.4). |
| L3 | Review after publication | Reviewers inspect pinned source proof and the corresponding wiki revision. | Golden recall, rubric distribution and unresolved review items (§6). |
| Report and pilot gate | Finalization and later review revisions | Join the final selected attempts, layer states, calibration and review revision by the identity in FR-EVAL-17. | Store the decision and its reasons per repo and profile. The API and viewer read the same revision (§7). |

Promptfoo can drive isolated fixture cases. LlamaIndex supplies reference formulas for retrieval. LangChain can parse structured output if the product already uses it. These tools are optional and have no authority to publish a wiki, approve a pilot or bypass model access checks. Appendix B pins their source and licenses.

### 2.2 Execution order and failure boundaries

The sequence follows one profile of one repository. Repeat the page portion for every planned page. Publication waits for the selected results of the whole page set. The optional regeneration is bounded per page.

```mermaid
sequenceDiagram
    participant W as page.write
    participant E as Evaluator
    participant D as Evaluation store
    participant P as repo.publish
    participant S as Published search
    participant R as Report and review
    W->>E: S9 candidate, hash and evidence bindings
    E->>E: S9b L0 page checks and sampled L1
    E->>D: Save initial attempt, verdicts and calibration ID
    opt Calibrated page failure and repair enabled
        E-->>W: Request one regeneration with feedback
        alt Valid new candidate
            W->>E: New hash after S9 validation
            E->>E: Repeat S9b once
            E->>D: Select rechecked attempt and retain initial results
        else Regeneration fails
            E->>D: Retain prior valid candidate and warning
        end
    end
    W->>P: Selected page set after all page jobs finish
    P->>S: Stage index documents for the candidate run
    alt Pages and indexes ready
        P->>P: S10 switch publication pointer atomically
        P->>E: Schedule S11 with pinned publication ID
        E->>S: Retrieve sections for each selected probe
        S-->>E: Ranked sections from that publication
        E->>D: Save repo L0 and L2 results or explicit gaps
        D-->>R: Final selected results and layer states
        R->>R: Compute provisional decision
        R->>D: Append authorized L3 review decisions
        D-->>R: Recompute report revision and pilot decision
    else Publication fails
        P-->>R: Keep previous publication and report the failed run
    end
```

A failed S10 must never redirect S11 to the previous wiki. After a successful S10, an unavailable index or exhausted model budget leaves the published wiki readable. Record the affected layer as partial or failed. A missing mandatory review yields an incomplete pilot decision unless another complete metric already fails. A later review changes the report revision without changing page content.

### 2.3 L2 data boundary and diagnosis

The following diagram expands the L2 block. The private answer key travels directly to the scorer. The model sees only the question and the retrieved text that fits the context budget.

```mermaid
flowchart TD
    F["Frozen eligible facts and pack templates"] --> Q["Build and select probes"]
    Q -->|Question and publication ID| S["Search wiki · top five sections"]
    Q -->|Expected value and type| C["Typed scorer"]
    S -->|Ranked IDs and anchors| T["Retrieval diagnostics"]
    S -->|Hits| B["Trim sections to budget"]
    B -->|Retained spans| T
    B -->|Question and visible text| A["Answer model · one call"]
    A -->|Answer or abstention| C
    S -->|Successful search with no hits| N["Unanswered miss"]
    N --> C
    S -->|Index or access failure| U["Record operational gap"]
    A -->|Retries exhausted| U
    C -->|Correct or missed| R["L2 report"]
    T -->|Hit, recall, rank and retention| R
    U -->|Partial or failed| R
```

For a wrong answer, inspect the trace from left to right in the table below. The first missing piece identifies the stage to investigate.

| Check | If it fails |
|---|---|
| Does the expected fact have independently confirmed source proof? | Review extraction and the golden set. A missing fact may have prevented a probe from being created. |
| Is the supporting fact visible in the selected wiki version? | Inspect planning, pruning, citations and the published page hash. |
| Did search return a relevant anchor? | Inspect the pinned index, profile filter and rank. |
| Did the supporting span reach the model? | Inspect trimming and context allocation. |
| Did the answer match the typed expectation? | Compare the delivered text with source proof before attributing the error to generation, answering or scoring. |

## 3. L0 — Structural integrity and coverage

- FR-EVAL-21. Resolve each rendered source occurrence to its canonical repository path, snapshot, inclusive one-based range, originating call or generated fact and page anchor. Check the file against the indexed snapshot, never a moving branch. A range must satisfy `1 <= start <= end <= line_count`. Reject excluded files, unresolved targets and malformed ranges before exposure (AR-1). A permitted file-only reference can prove file existence. Report it separately and never use it as line-level support. Record rejected candidates even if the published page is clean.
- FR-EVAL-22. For writer citations, check overlap with the same path and allowed evidence of the exact call that produced the text, including section and repair calls. For a generated row, verify the producing fact or graph evidence and its range. Do not add those labels to the writer's set. Report raw and final counts for writer, generated and combined output. Compute validity as valid occurrences / all occurrences and grounding as grounded occurrences / all occurrences. An invalid occurrence cannot be grounded. Apply the parent's file-only allowed-path rule separately from line-level support. The pilot uses final combined counts. Also expose writer-only G2 to detect dilution by generated tables.
- FR-EVAL-23. For each enabled SP `each_mentioned_in` check, enumerate distinct eligible fact keys from the pinned fact store **before** reading pages. Restrict matches to the check's declared document types in the same profile. Match a visible key or a rendered item bound to the exact key by generation provenance. A file list, planner scope, hidden marker, navigation-only index, unrelated substring or failed page cannot establish coverage. Store matching page keys and anchors, missing keys and the extractor status. A key repeated on five pages counts once. Compute coverage per check as distinct covered keys / distinct eligible keys.
- FR-EVAL-24. Validate required document types, required H2 sections, empty sections, duplicate keys, parent cycles, orphan pages, broken internal anchors and unresolved contracts. Resolve cross-profile links against the exact published tree, but do not let a sibling profile satisfy this profile's coverage. A fixed empty-section message preserves structure only. Record each failure with a page and anchor where available.

| Functional check (FA-EVAL-01) | Required target |
|---|---|
| Screen | Screen Specification or Feature item |
| Write entry | Use case, including an explicitly folded use case under FA-PRF-03 |
| Business rule | Rule catalogue entry |
| Role | Actors page |
| State transition | Lifecycle item with matching entity, field and direction |
| Open unknown | Open Questions item |

For FA-EVAL-04 also report Brief items by confidence, removed sentences, unknowns by kind and state, consensus decisions / attempted names, truncated flows / use cases and template replacements / eligible phrased slots. Separate template-only query slots from model fallbacks. A test-name match in a scenario is an estimate, never a test execution result.

## 4. L1 — Claim verification

- FR-EVAL-25. Freeze the sample from planned content pages per repository and profile. In `all` select all. In `sample` include all high-importance pages, then fill to at least `ceil(eval.l1_ratio × eligible_pages)` in ascending SHA-256 order of a canonical JSON array of repo, snapshot, profile, language and page key. Default ratio is 0.30. Report the actual sample and non-content exclusions. Keep failed selected pages in the sample. In `off` skip L1 and suppress L1 actions.
- FR-EVAL-26. Split final Markdown into numbered evidence units with stable page anchors and source offsets. Use JSON extraction to split independent assertions in prose, list items and table cells. Derive generated row claims and graph edges directly from their bindings. Preserve subject, predicate, object, direction, modality, condition, negation and scope. Bind each claim to its own cited ranges or the paragraph's Sources line. Exclude headings, navigation and code listings from prose scoring. Each eligible unit must have claims or an explicit non-claim reason. An unparsed unit makes the measurement partial. Missing citation evidence on an actual assertion yields `unverifiable`.

| Claim | Code-first decision input | Common false positive to prevent |
|---|---|---|
| A calls B | Resolved IDs and directed call site | Matching a bare name in another file |
| Handler exposes a route | Method, route, qualified handler and owning service | Similar URL with another HTTP verb |
| R may perform U | Permission matrix and applicable server guard | UI visibility alone |
| State or validation rule | Entity, field, edge, comparison, bound and units | Reversed transition or missing boundary |
| Exception or lock behavior | Entry, reachable raise site, read origin and handler | Reusing a locked write's wording on an unlocked view |
| Message shown | Bound UI handler and rendered message | Substituting server text for a client override |

- FR-EVAL-27. An exact evidence-backed match or explicit conflicting value decides the structural claim in code. An inferred path, an incomplete graph or absence of a matching edge does not prove a contradiction. For unresolved claims with evidence, use FR-EVAL-11..13. With no admissible evidence, do not call the judge. Record the decision source, fact IDs, range references and reason.
- FR-EVAL-28. Send one claim and only its cited redacted excerpts to each judge at temperature 0. Use the effective judge budget from FR-GEN-74 and §16.5, with at most 200 output tokens per verdict. If the evidence cannot fit, mark the claim unverifiable with reason `evidence_over_budget`. Require JSON of the form below. For a decisive vote, verify a nonempty contiguous quote inside one supplied range after line-ending normalization only. A missing, fabricated or out-of-range quote downgrades the vote to unverifiable. Never search neighboring lines for support.

~~~json
{"verdict":"supported","quote":"return session.scalar(query)"}
~~~

- FR-EVAL-29. Use the configured odd vote count (default 3). Vary evidence ordering and prompt wording. Rotate permitted models when available. Require more than half of the configured votes for the same verdict. With no majority use unverifiable. An exhausted call failure cannot reduce the denominator. Mark operational gaps partial. Record `self_judged` when any judge is the writer. Structural decisions do not require a judge call.
- FR-EVAL-30. Calibrate the exact judge configuration against independently labeled true claims from facts and golden facts and false mutations of method, target, path, number, direction or condition. Recheck each mutation against proof and discard ambiguous mutations. Keep calibration items disjoint from the scored pilot items. Record the confusion matrix for contradicted versus other, sample size, precision `TP/(TP+FP)`, recall `TP/(TP+FN)` and exact three-way agreement with labels. Recalibrate on model, prompt, voting mode, redaction or rule revision change and weekly on a sample. Missing, expired or undefined precision, or precision below `eval.judge_min_precision` (default 0.85), disables L1 badges and repair. Show scores as uncalibrated. A self-judged score still requires calibration.
- FR-EVAL-31. Page faithfulness is `S/(S+C+U)` for supported, contradicted and unverifiable claims. Repo mean is the arithmetic mean of measured page scores. Repo contradicted share is `sum(C)/sum(S+C+U)`. Report both denominators, selected pages without scores and breakdown by profile. A complete calibrated page with any contradiction or faithfulness below `eval.page_min` (0.80) gets a low-confidence badge. If `eval.repair_on_fail` is true, regenerate once with the contradicted claims as feedback, rerun S9 and S9b, and publish the rechecked candidate under the normal validation rules. If regeneration fails, keep the prior valid candidate and its warning. Never schedule a second repair or count both attempts in the final mean.

## 5. L2 — Can readers answer questions from the wiki?

- FR-EVAL-32. Instantiate SP and FA-EVAL-03 templates from eligible, evidence-backed facts with known answers before searching. Freeze probe ID, question, language, profile, fact key, expected answer type, proof and capability. Reject ambiguous questions with multiple incompatible answers and report exclusions. For a set question collect all applicable members. Deduplicate by profile, template and fact key. Select at most 50 probes per repository across profiles, cycling through profile and fact-kind groups in stable order, then by the hash order of probe IDs. Record unsampled groups. A missing page never removes a probe.
- FR-EVAL-33. Use `search_wiki` on the exact published run, repo, language and profile. Retrieve the top five sections, trim to the effective budget in rank order and record keys, anchors and scores. Filter before ranking. Use one temperature-zero answering call per probe with the question and those sections only. With zero hits record an unanswered miss without a call. Never search code, expose the expected value or follow links. Store whether an independently known answer-bearing anchor was retrieved when such a mapping exists.
- FR-EVAL-34. Score in code. Normalize Unicode to NFC and collapse whitespace. Preserve case for identifiers, paths and case-sensitive values. Compare typed booleans, numbers with units, methods, identifiers and unordered sets exactly after normalization. For free text, case-fold, tokenize Unicode words and compare normalized exact text first, then multiset token F1 `2 × shared_tokens / (expected_tokens + actual_tokens)` at ≥0.85. Reject changed numbers, negations and comparison operators before fuzzy scoring. Templates MUST declare language-specific polarity terms or use exact comparison. Empty answers and abstentions are misses. Accuracy is correct / selected probes. Report no-hit, wrong answer, abstention and operational failure separately. A failed index or exhausted provider retry makes L2 partial. The LLM never grades its answer.
- FR-EVAL-35. Run all probes on the pinned index even if a newer publication exists. Do not count a stale snapshot or unauthorized result. For FA-BRF-41, carry a capability's complete measured accuracy below 0.5 or a reader flag into the next Brief as inferred with an unknown. No probes means unknown performance, never automatic failure.

## 6. L3 — Pilot review and feedback

- FR-EVAL-36. Register at least 20 independent golden facts per pilot repository through repo settings. Each contains one assertion and one or more proof ranges. Freeze their version and applicable profiles before the run. Validate proof against the run snapshot. A stale proof needs review and prevents a complete decision. A reviewer marks each fact `covered`, `partial`, `wrong` or `missing`, with page and anchor for every match. A complete assertion with its conditions and no contradictory rendering earns one hit. Golden recall is hits / all applicable golden facts. Partial credit does not count as a hit.
- FR-EVAL-37. Review the L1 sample plus pages selected by the pilot owner for missing critical behavior. Record one rubric result per page and reviewer, evidence and rationale. Use `correct`, `partly`, `wrong` or `missing-important`. Report the distribution and a separate descriptive rubric score with weights 1, 0.5, 0 and 0 respectively. A designated reviewer resolves disagreements before finalization. Missing-important items remain visible alongside the score.
- FR-EVAL-38. A reader submits a flag using the existing feedback route. Resolve the page and anchor in the authorized workspace and attach the observed run and content hash. Keep a flag on its original revision if the anchor moves. Treat feedback as untrusted data and provide redacted, relevant flags to the next writer for verification. A flag is a review signal, never an automatic contradiction or a direct page edit.

## 7. Decision rules and report contract

### 7.1 Pilot gates

- FR-EVAL-39. Apply FR-EVAL-05 to each pilot repository and enabled profile. Report both the aggregate and the failing scope. No average across repositories or profiles can cancel a failed check. A pilot decision is independent of whether the wiki is already readable.

| Metric | Pass condition | Evidence |
|---|---:|---|
| Final citation validity | 100% | L0 occurrence counts |
| Final citation grounding | ≥90% | L0 evidence joins |
| Coverage | ≥90% for every applicable pack or profile check | L0 eligible keys and misses |
| Mean page faithfulness | ≥0.85 | Complete calibrated L1 sample |
| Contradicted share | ≤2% | Complete calibrated L1 claim counts |
| Probe accuracy | ≥75% | Complete L2 results |
| Golden-fact recall | ≥70% | Adjudicated L3 pilot set |

- `fail` when any complete, eligible metric misses its threshold. Also list incomplete measurements.
- `incomplete` when no measured threshold fails but a required layer lacks evidence, calibration, valid proof or sufficient pilot data.
- `pass` only when all required thresholds are demonstrated. Aggregate decisions use the same precedence. An ordinary non-pilot run may have no L3 review and cannot claim pilot acceptance.
- The parent FR-EVAL-02 remains the publishing policy. Coverage below the configured `eval.repo_min_coverage` (default 0.90) adds a warning. Page badges use §4. A pilot failure alone does not unpublish a repository. Invalid reader links remain prohibited by AR-1.

**Worked example.** Two scored pages have (S,C,U) of (9,1,0) and (4,0,1). The mean is (0.90 + 0.80)/2 = 0.85. Contradicted share is 1/15, about 6.67%. With a calibrated judge the first page receives a badge. The second does not, since 0.80 equals the page threshold. The pilot fails on contradicted share even though mean faithfulness passes.

### 7.2 Persistence, interfaces and UI

- FR-EVAL-40. Extend the parent §19 records. For `eval_result` persist profile, scope (page or repo), attempt, input hash, state, timestamps, metrics and detail references. Enforce one current row per run, repo, profile, layer, scope, page key and attempt using a non-null normalized scope key for repo rows. Reject a conflicting hash for the same attempt. Preserve prior attempts and mark the selected final attempt. Keep vote distributions and calibration IDs in details. Version reviewer decisions by reviewer and evaluated object. Reuse `judge_calibration`, `golden_fact` and `review_item`. Store large redacted artifacts in the existing encrypted report store.
- FR-EVAL-41. Extend `GET /api/runs/{id}/report` with the manifest, layer states, denominators, missing items, calibration, token and call counts, costs when metered, timings, errors, exclusions and decision reasons. Serve the same revision in the S3 JSON report. Expose the corresponding page summary through `list_pages` and `read_page` by joining results at read time. Never rewrite published Markdown. The response below is a page fragment, not a complete run.

~~~json
{
  "profile": "wiki@1",
  "page_key": "orders/api",
  "layer": "L1",
  "state": "complete",
  "attempt": 1,
  "selected": true,
  "calibrated": true,
  "self_judged": false,
  "claims": {"supported": 9, "contradicted": 1, "unverifiable": 0},
  "faithfulness": 0.9,
  "low_confidence": true,
  "reasons": ["contradicted"]
}
~~~

| Operation | Contract |
|---|---|
| GET/PUT `/api/workspaces/{ws}/repos/{repo}/settings` | Existing golden facts and settings. Reject invalid proof bounds and unauthorized repo paths. |
| POST `/api/workspaces/{ws}/feedback` | Existing page_key, anchor and text. Bind run server-side. Reject inaccessible or unknown targets. |
| PUT `/api/runs/{id}/evaluation/reviews/{review_id}` **(author's call)** | Proposed reviewer-only operation. Accept repo, profile, target kind, target key, content hash, rating, proof references, rationale and expected revision. Return the saved revision. Identical retries are idempotent. Return 409 for stale input and 422 for invalid rating or proof. Use the product's existing review operation if equivalent. |

- UI-EVAL-01. On the page footer show sampled status, faithfulness, contradicted/total, confidence and a link to evidence or the reason a score is unavailable. Show uncalibrated and self-judged indicators separately. Keep Report inaccuracy available under the workspace permission rules.
- UI-EVAL-02. The run report filters by repo, profile, layer, status and issue. Show coverage misses, claim proof, retrieved anchors, reviewer decisions and baseline deltas. Display text labels alongside color. Readers without source access see only permitted summaries.

### 7.3 Operational requirements

- NFR-EVAL-01. Enforce workspace, repository and classification checks on jobs, model selection, search, artifacts, proof and every read or write. Recheck permission on access. Redact before prompt construction, caching, storage and display. Treat all source, page and feedback content as untrusted data. Do not log prompts, quotes or raw source. Apply parent NFR-01..08 and retention to all evaluation copies.
- NFR-EVAL-02. Reuse FR-JOB limits, leases, cancellation, model slots and retry behavior. Include extraction, votes, calibration, optional repair and probes in estimates. Stop new calls on cancellation or exhausted budget and report outstanding work. Never switch to an unauthorized provider. Purge evaluation artifacts with their run and preserve the required content-free audit trail.
- NFR-EVAL-03. Every result must be reproducible from its manifest and recorded redacted inputs or their retained immutable references. Report nondeterministic model variation separately. A trend comparison MUST flag changed settings, sample membership, snapshot, index, model or rubric before presenting a delta.

## 8. Experiment and regression protocol

- FR-EVAL-42. Preserve G1–G4 (plan coverage, citations, budgets and tree shape) and H1–H3 (capabilities, use cases and token use) as experiment measures. Report the historical review rubric separately. C means correct, W contradicted and V vague or unverifiable. The counting unit is one scored sentence, table row or diagram edge. Count repeated locations individually and record unique defect causes separately. Show missing facts, false removals, broken text and template usage alongside C/W/V. Never substitute these shares for calibrated L1 or independent recall.

| Comparison | Code-first | GA check 41 | Purpose |
|---|---|---|---|
| A | Off | Off | Patched control |
| B | On | Off | Effect of generated parts |
| C | Off | On | Effect of verification on prose |
| D | On | On | Combined behavior and cost |

1. Freeze the same source, extraction inputs, hardware/model configuration, pack versions, language, depth, selected page keys, probes, evidence and rubric. Use an isolated output directory for each arm. A missing page stays in the coverage and probe denominators. Compare B–A, C–A and D–B. The original round 15 revision is a separate historical baseline.
2. Use the order fixture for deterministic contracts, the audited Umwelt-OS slice for regression and a previously unseen snapshot per pilot preset for acceptance. Keep tuning and acceptance data disjoint. Run the parent AC-26 16K/64K comparison with the same fixture.
3. For a live comparison, use at least three fresh generations per arm **(author's call)**. Record per-run raw counts, median and range, cache hits, wall time, actual input/output tokens, failure and retry counts. Separate generation, verify and evaluation costs. Blind reviewers to the arm. Report lost correct details and recovered facts together.
4. Run the citation checker pinned to the source revision and split merged caches by profile. Exact and ±5-line identifier hits are lexical diagnostics. Historical slice19 and slice28 values and the patched CLI belong to parent Appendix B.7. No post-patch live quality score is asserted here.

## 9. Reuse map

| Component | Decision | Product responsibility |
|---|---|---|
| SP checks, probe templates and FA-EVAL-01..04 | REUSE | Bind to frozen fact keys, profile document types and locale. |
| GA citation parsing, generated-part bindings and validation | CHANGE | Preserve origin and call-specific evidence through rendering. Score the final candidate independently. |
| Experiment `understanding/evaluate.py` and `experiment-tools/check_citations.py` | CHANGE | Reuse fixture expectations and regression diagnostics. Replace checkout access with the product snapshot contract. |
| GA `verify.py` | REUSE for generation only | Record its cost separately. Its narrow correction policy does not implement the calibrated judge. |
| Published search, jobs, ACL, report store and feedback | REUSE | Pin reads and attach evaluation results to immutable versions. Product availability remains **(unverified)**. |
| Claim extraction, calibrated judge, typed probe scorer, L3 review and pilot aggregation | NEW | Implement in the existing evaluator and job chain. |

## 10. Delivery plan and acceptance tests

| Phase | Exit evidence |
|---|---|
| P1b | Manifest, L0, publication-safe reports and permission checks. Parent AC-40 and AC-210..212. |
| P1d | Functional coverage and Brief metrics on the order fixture. AC-213. |
| P2 | Calibrated L1, L2, L3, feedback and pilot decisions. Parent AC-26 and AC-41..44 plus AC-214..226. |

| ID | Given / When / Then |
|---|---|
| AC-210 | Given ten eligible endpoint keys and nine documented in allowed page types, When one key appears twice and another only in the index, Then coverage is 9/10 and the missing key is listed. |
| AC-211 | Given a generated row citing a valid source outside the writer's set, When a writer copies its label, Then the generated row is scored independently and the writer occurrence cannot inherit grounding. |
| AC-212 | Given a failed extractor and zero facts, When L0 finalizes, Then coverage is null with a failure reason. A successful extractor with no applicable facts instead yields not_applicable. |
| AC-213 | Given a folded command use case, an uncatalogued rule and an open unknown, When evaluating functional@1, Then count the linked command, report the missing rule and check the unknown on Open Questions. |
| AC-214 | Given ten planned pages including four high-importance pages, When sample ratio is 0.30, Then all four are selected and replay yields identical keys. |
| AC-215 | Given one supported vote with a valid quote, a second vote citing another range and a third abstention, When consensus runs, Then the result is unverifiable. An exact graph-backed call requires zero judge votes. |
| AC-216 | Given calibration TP=17, FP=3 and FN=2, When the default threshold is applied, Then precision 0.85 permits gating. With one more false positive or a changed prompt awaiting calibration, Then badges and regeneration are suppressed. |
| AC-217 | Given a calibrated failing page and repair enabled, When the retry also fails the quality threshold, Then retain both attempts, score the final candidate once and never schedule another repair. |
| AC-218 | Given four probes with three correct and one no-hit, When scored, Then accuracy is 0.75. Removing the sole supporting page for one correct probe reduces the score to 0.50 under scripted answers. |
| AC-219 | Given expected HTTP status 403 and answer 401, When the answer otherwise matches the prose, Then the typed scorer rejects it. The answer prompt contains only the question and up to five sections. |
| AC-220 | Given 20 golden facts, 14 fully covered, three partial and three missing, When adjudicated, Then recall is 0.70. With one stale proof, Then pilot evidence is incomplete. |
| AC-221 | Given a newer publication while L2 runs, When a leased job retries, Then it searches the original version and writes one result. A different workspace cannot read the proof or submit a review. |
| AC-222 | Given the worked example in §7.1, When the pilot is evaluated, Then mean faithfulness passes, contradicted share fails and the aggregate decision is fail. With L2 disabled and all other gates passing, Then the decision is incomplete. |
| AC-223 | Given a flagged capability and another with complete L2 accuracy 1/3, When the next Brief is built, Then both become inferred with an unknown. A capability with no probes and no flag is unchanged by this rule. |

## 11. Risks, decisions and open points

| Risk | Mitigation |
|---|---|
| Facts and generated pages share the same extraction mistake | Independent golden proof, held-out repositories and per-pack coverage gaps |
| Deleting content improves apparent precision | Report missed facts, unanswered probes and false removals alongside faithfulness |
| A weak judge biases its own writer | Blind votes, mutation calibration, explicit self-judged status and human adjudication |
| Expensive checks silently reduce the sample | Freeze membership before execution and expose incomplete work and token use |

| ID | Decision or open point |
|---|---|
| D-EVAL-1 | Keep the two evaluation stages and read-time joins from the parent. L3 may update report revisions after publication. |
| D-EVAL-2 | Use deterministic sampling and typed comparisons. Preserve the original pilot thresholds. Additional experiment targets require a separate owner decision. |
| Q-EVAL-1 | Select actual held-out pilot repositories and named reviewers under parent Q-3. Until selected, fixture results are regression evidence only. |
| Q-EVAL-2 | Confirm the product's reviewer permission and equivalent review operation. Default to authorized workspace reviewers only, with no direct edits to wiki pages. |
| Q-EVAL-3 | Confirm the deployed judge budget where the parent's sizing estimates differ. Use the smaller configured limit and effective context budget, with a 200-token verdict cap. |

## 12. Left to the builder

Choose PostgreSQL indexes, worker batching, artifact serialization and UI layout within the existing product conventions. Preserve the measurement denominators, immutable inputs, authorization, failure handling, calibration and report semantics in this document.

## 13. Reference map

| Reference | Contract |
|---|---|
| SPEC-CWIKI-001 §§9–15, §16.3, §19, §20 | S9b/S11, FR-EVAL, FR-READ, settings and API, storage and parent AC-26, AC-40..44 |
| SPEC-CWIKI-001-SP §2 | Pack checks and multilingual question/answer templates |
| SPEC-CWIKI-001-GA §§8–10 and Appendix A | D-42, claim cleanup, G1–G4, developer audit units |
| SPEC-CWIKI-001-FA §§3–6 and Appendix A | FA-BRF-41, FA-EVAL-01..04, H1–H3, functional audit |
| SPEC-CWIKI-001 Appendix B.1 and B.7 | Fork `7c196bd` plus the documented 19-file patch, test scope and reproducible citation replay |

## Appendix A. How to diagnose one wiki run

### A.1 What the seven pilot metrics tell the owner

Suppose a wiki describes a task service. The view and update operations both return “Task not found”. Only the update takes a row lock. A wiki can cite a real line and still attach the update's lock to the view. It can also describe the view correctly while omitting the update. The evaluator therefore keeps accuracy, completeness and usefulness separate.

The counts below are a **synthetic example** for one repository, one profile and one snapshot. They are independent of the historical audits. Assume all required layers are complete, calibration is valid and every other coverage check passes.

| Question | Calculation | Result against §7.1 | What to inspect first |
|---|---|---|---|
| Can a reader open the references? | 100 valid occurrences / 100 final occurrences | 100%, pass | Snapshot pin, path normalization and inclusive range bounds |
| Did the writer or generator have the cited evidence? | 92 grounded / 100 final occurrences | 92%, pass | Originating call's allowed ranges and generated fact IDs |
| Is every required category documented? | 19/20 endpoints, 8/10 rules | 95% and 80%, fail on rules | The two missing rule keys and their assigned page types |
| How much of a typical measured page is supported? | Mean of page scores 9/10 and 4/5 | 85%, pass | Unverifiable statements and missing proof on each page |
| How often is a claim explicitly wrong? | 1 contradiction / 15 claims | 6.67%, fail | View statement that borrowed the update lock |
| Can readers answer questions from the wiki? | 3 correct / 4 selected probes | 75%, pass | Query, ranked anchors, actual prompt and typed answer |
| Does the wiki capture independently known behavior? | 14 complete / 20 reviewed golden facts | 70%, pass | Missing conditions and omitted behavior, including facts the extractor missed |

The pilot **fails** on rule coverage and contradicted share. The repository remains readable with a coverage warning. The first page in §7.1 gets a badge even though its individual faithfulness is 90%. An uncalibrated L1 would instead supply diagnostic counts only. The complete coverage failure would still determine the pilot decision.

### A.2 Evidence path and attribution

For this example, give each operation its own fact and anchor. The actual product stores full FR-READ-01 keys. The simplified records below illustrate the joins.

~~~json
{
  "snapshot": "fixture-v1",
  "claim": {"id": "c7", "anchor": "tasks/view", "operation": "view", "predicate": "row_lock", "value": true},
  "evidence": [
    {"id": "view.read", "operation": "view", "row_lock": false, "site": "tasks.py:12-18"},
    {"id": "update.read", "operation": "update", "row_lock": true, "site": "tasks.py:32-39"}
  ],
  "decision": {"verdict": "contradicted", "method": "code", "proof": ["view.read"]}
}
~~~

1. **L0.** Resolve the rendered citation and look up its writer call or generated binding. Even a valid, allowed range cannot establish that a lock was taken.
2. **L1.** Join by snapshot, operation, reachable site and operand. The fixture explicitly establishes an unlocked read for `view`. A missing lock fact would yield insufficient evidence. Never infer `false` from a missing attribute or borrow the update's evidence because the messages match. Resolve deterministic claims before requesting judge votes.
3. **L2.** Freeze “Does viewing a task lock the row?” and the typed answer `false` from the fact. Search the same publication for the question. Give the answerer only the question and ranked wiki sections. Return a miss if it answers `true`, even when it quotes the wrong wiki sentence accurately.
4. **L3.** A reviewer checks the read and write paths against independent source proof. If the extraction missed the unlocked view entirely, record a golden-fact miss and fix the extractor. Probes generated only from extracted facts would have missed that gap.

### A.3 Minimal orchestration algorithm

~~~text
admit(manifest):
    freeze eligible fact keys, applicable checks, expected probe answers and review set version
    freeze sample from the planned pages as soon as the plan is available

page_write(candidate):
    for attempt in [0, 1]:
        final = validate_and_optionally_verify(candidate)
        l0 = check_page(final, fact_bindings, allowed_by_call)
        l1 = score_if_selected(final, sample, calibration)
        store_attempt(final.hash, attempt, l0, l1)
        if attempt == 1 or not (repair_enabled and calibrated_failure(l1)): break
        candidate = regenerate_once(final, l1.contradictions)
        if candidate failed: retain_previous_valid_attempt_and_warning(); break
    select_final_valid_attempt_or_record_placeholder()

repo_evaluate(publication):
    assert publication matches manifest and selected page hashes
    for check in applicable_checks:
        eligible = frozen_keys[check]
        hits = eligible intersect visible_bound_keys(publication, check.doc_types)
        record(check, len(hits), len(eligible), sorted(eligible - hits), extractor_status)
    for probe in selected_probes:
        sections = search_wiki(publication, probe.question, k=5)
        answer = answer_once(probe.question, trim_to_budget(sections)) if sections else abstain
        record(probe.id, ranked_ids(sections), score_typed(answer, probe.expected))
    join_current_results_and_reviews()
    return fail if any_complete_metric_fails else incomplete if required_evidence_missing else pass
~~~

The loop sketches the successful path. §§2–7 own cancellation, placeholders, invalid candidates, regeneration fallback and score eligibility. Keep the answer key in the scorer process or job payload outside the answer prompt. The evaluator can materialize both retrieval and answer diagnostics from one search and one answering call.

### A.4 Distinguish retrieval failures from answer failures

FR-EVAL-43. Where independent relevance labels exist, report these **diagnostic metrics** alongside probe accuracy **(author's call)**. They do not change FR-EVAL-05. Let `R` be the set of acceptable supporting section IDs fixed by reviewers or by independently traced evidence. Let `K` be the first five distinct ranked section IDs, using page key plus anchor within the pinned profile. Deduplicate in rank order within the returned five. Preserve a removed target's ID in R. Exclude probes without relevance labels from retrieval metrics only, and display labeled / selected counts.

| Metric per labeled probe | Formula | Meaning |
|---|---|---|
| Hit@5 | 1 if K intersects R, otherwise 0 | Was at least one relevant section returned? |
| Recall@5 | number of distinct shared IDs / size of R | How many of the expected sections were found? |
| Reciprocal rank@5 | 1 / first relevant rank, or 0 for no hit | How far down did the first relevant section appear? |
| Evidence retained | 1 if a relevant section's supporting span survives prompt trimming, otherwise 0 | Did the answerer actually see the relevant passage? |

Average each metric over applicable probes. The average reciprocal rank is MRR@5. Compute evidence retention only with known supporting spans and report its own denominator. A successful empty search scores zero on labeled probes. An operational search failure makes the measurement partial. Do not infer relevance from the answerer's own output.

| Probe | Expected sections | Top five, in order | Hit | Recall | Reciprocal rank | Answer |
|---|---|---|---:|---:|---:|---|
| View lock | A | B, A, C, D, E | 1 | 1 | 0.5 | Wrong |
| Update and failure | B, F | B, C, D, E, G | 1 | 0.5 | 1 | Correct |
| Delete conflict | H | A, B, C, D, E | 0 | 0 | 0 | Abstain |

This separate synthetic example gives Hit@5 = 2/3, Recall@5 = 0.50, MRR@5 = 0.50 and answer accuracy = 1/3. A correct answer on the second probe does not prove full evidence coverage.

| Observed failure | First diagnostic action |
|---|---|
| Expected fact absent from extraction | Inspect the pack, graph completeness and independent golden proof. |
| Fact present but no visible binding | Inspect page planning, content removal and the required document type. |
| Evidence on a page but outside top five | Inspect indexing, access filters, chunk boundaries and ranking against the pinned version. |
| Evidence retrieved but trimmed | Inspect section size and context packing before changing the model. |
| Evidence delivered but answer wrong | Check the wiki claim against source, then the answer prompt and typed scorer. |
| Judge disagrees with confirmed proof | Review the claim split, quote alignment and calibration set before acting on the verdict. |

## Appendix B. Open-source implementation options

### B.1 Selection and evidence

The GitHub API reported the star counts below on 2026-12-13. Each selected repository exceeded 20,000 stars and its root license was checked at the linked commit. Counts change. The license and specific source file are pinned separately from the popularity snapshot. This is an engineering shortlist **(author's call)**. No external package is required by the acceptance contract.

| Project and source | Stars | License | Use in Code Wiki | Boundary |
|---|---:|---|---|---|
| [Promptfoo](https://github.com/promptfoo/promptfoo) · [Python assertion](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/src/assertions/python.ts) · [factuality handler](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/src/assertions/factuality.ts) | 28,305 | [MIT](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/LICENSE) | Optional offline regression runner for the four arms, calling trusted Python assertions over fixture outputs | The generic factuality handler delegates grading to an LLM. Its score cannot substitute for the calibrated L1 contract. |
| [LlamaIndex](https://github.com/run-llama/llama_index) · [retrieval metrics](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/llama-index-core/llama_index/core/evaluation/retrieval/metrics.py) · [faithfulness evaluator](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/llama-index-core/llama_index/core/evaluation/faithfulness.py) | 53,243 | [MIT](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/LICENSE) | Reference for binary hit rate, first relevant reciprocal rank and recall. Use an adapter only if already installed. | Handle empty retrieval explicitly. The default YES/NO faithfulness prompt can accept partial support. It lacks the three required verdicts and exact quote gate. |
| [LangChain](https://github.com/langchain-ai/langchain) · [Pydantic output parser](https://github.com/langchain-ai/langchain/blob/628c4a870e6ce51826bd784930ba6d3ec50542c2/libs/core/langchain_core/output_parsers/pydantic.py) | 150,722 | [MIT](https://github.com/langchain-ai/langchain/blob/628c4a870e6ce51826bd784930ba6d3ec50542c2/LICENSE) | Optional parsing adapter for structured claims and votes in an existing LangChain deployment | Parsing validates shape. Code Wiki still owns quote matching, snapshot binding, vote counts and gate eligibility. |

### B.2 Recommended implementation order

1. **Product runtime.** Keep the evaluator in the existing workers. Use fact-key set operations for L0, strict schema validation and a deterministic vote reducer for L1, the existing search API and Appendix A.4 arithmetic for L2, and the authorized review store for L3. A direct implementation avoids introducing another model gateway or duplicating the search index.
2. **Offline comparison.** Start with the existing fixture runner and pinned citation checker. Add Promptfoo only if the team needs a shared comparison harness. Supply one trusted case per snapshot, profile, arm and seed. Run the approved adapter, parse its redacted result, assert expected counts and failure reasons, and archive the manifest with the output. A benchmark attempting to execute instructions or assertion code from repository content must fail before execution.
3. **Adoption checks.** Before installing anything, verify the exact package version, subpackage terms, transitive licenses, supported runtime and security review. Preserve MIT notices when redistributing code. Disable external sharing, telemetry and unapproved provider calls. Use synthetic fixtures or approved redacted artifacts only. No third-party implementation was installed or benchmarked as part of this specification.

### B.3 Additional acceptance tests

| ID | Given / When / Then |
|---|---|
| AC-224 | Given the three labeled probes in A.4, When the evaluator scores retrieval and typed answers, Then it returns Hit@5 = 2/3, Recall@5 = 0.50, MRR@5 = 0.50 and accuracy = 1/3. Repeating B in the second result cannot increase recall. |
| AC-225 | Given a fourth probe without labels and a valid correct answer, When aggregated, Then retrieval denominators stay at three and accuracy becomes 2/4. If a known supporting span is trimmed from a hit, its hit stays one and retained evidence becomes zero. |
| AC-226 | Given the view and update fixture in A.2, When the explicit view lock value is removed, Then a missing value alone cannot prove contradiction. A separate locked update cannot support the view claim. |
