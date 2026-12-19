# Brief: draft the implementation reference map (file map of the experiment fork)

Read only, except one output file:
`D:/Project/AIProject/template-specification/.superpowers/sdd/2026-12-09-deepwiki-open-experiment-plan/reference-map-draft.md`
Never read `deepwiki-open/.env` or any secret. No git writes. Describe the test repository only as "a web application". No names of people, no email.

## Purpose
The owner will build the real Code Wiki module by taking code from the experiment fork of deepwiki-open. The main spec gets a new appendix that tells the builder, for every part of the spec, which file of the fork to take, how much of it, and what is missing. You write that appendix as a draft (English, spec style: plain short sentences, tables, RFC 2119 only where normative). The controller inserts it into the spec.

## Inputs
- Fork (local clone): `D:/Project/AIProject/template-specification/deepwiki-open`, branch `code-wiki-experiment`, HEAD `65e84e0`; upstream pin `327da97`. Remote: https://github.com/RadteamBaoDA/deepwiki-open (branch `code-wiki-experiment`). Changed files: `git -C <clone> diff --name-status 327da97 HEAD -- api src tests`.
  - New package `api/services/wiki/understanding/` (about 50 modules), changed `api/services/wiki/tasks.py` (v2 path), `api/services/wiki/io.py`, `api/routers/wiki.py`, `api/schemas/repo.py`, `api/schemas/wiki.py`, `src/app/[owner]/[repo]/page.tsx`, `src/utils/wikiTask.ts`; tests under `tests/backend/understanding` (and services/routers/schemas).
  - These changed files are the owner's local configuration, not module code; list them as "do not take": `api/chat/_stream.py`, `api/clients/anthropic.py`, `api/config/embedder.json`, `api/config/generator.json`, `api/rag/pipeline.py`, `tests/test_token_budget_embeddings.py`. Engine v1 (`content.py`, `structure.py`, `prompts.py`, the v1 path of `tasks.py`) is the upstream engine, unchanged.
- Spec (EN), folder `D:/Project/AIProject/template-specification/specification/code-wiki/`:
  - main `2026-12-09-code-wiki-design.en.md` (SPEC-CWIKI-001 v1.6: stages, FR-*, §16 API/config, §19 data model, §22 reuse map, Appendix A);
  - FA companion `...-functional-algorithms.en.md` (v1.5: §1 signals S3b, §2 labels S4b, §3 System Brief S5b, §4 functional model S5c, §5 profile, FA-* ids);
  - GA companion `...-generation-algorithms.en.md` (v1.5: A1–A10, checks 1–41, D-41, D-42).

## Method
Read each module's docstring, top-level functions and imports, and enough body to say what it implements. Map it to spec sections and ids. Do not guess: if a mapping is not clear from the code, write "(unverified)".

## Output (the draft appendix)
Title: "Appendix B. Implementation reference: experiment fork (file map)". Contents:
1. Pin and status (5-8 lines): repo URL, branch, commit `65e84e0`, base `327da97`; what the code is (experiment engine v2 + functional track, tested by unit tests — count the test files and give the last suite result 1324 passed — and by 15 audit rounds on a web application); what it is not (no PostgreSQL/OpenSearch/S3 persistence of §19: it uses deepwiki-open's file cache; one LLM provider path; no auth/tenancy).
2. Pipeline map: one table, spec stage (S1…S10 / A1…A10 / FA §1–§5) -> entry function(s) and file(s).
3. File table, grouped (shared core; developer wiki engine v2; functional wiki; validation and checks; integration with deepwiki-open; frontend; tests): columns `File` | `Role` | `Spec sections / ids` | `Take` (`as is` / `adapt` / `skip`) with a short reason for adapt/skip | `Tests`. Every file of the understanding package appears once.
4. Not in the fork (the builder writes these new): D-42 (A8 `function_table`, `endpoint_table`, `guard_table`, A7 rule 4), check 41 verify pass, Z5 item 7 (tail-cut stub), the §19 data model and its storage, any §16 HTTP API or settings item that the fork does not expose (check `api/routers/wiki.py` and `api/schemas/*` against §16.3–16.5 and say which exist), anything else you find in the spec with no code.
5. Do not take: the owner's configuration files above, engine v1, test doubles or experiment-only helpers you identify (say why).
6. Experiment tooling that is not in the fork: an e2e driver and a citation checker were run from a local scratch folder (the controller may add them to the fork as `experiment-tools/`; write the row as "planned" with their roles: e2e driver posts a generation request and saves pages and run report; citation checker verifies file existence, line ranges and that cited lines name the symbols).

Keep it to what a builder needs; no history of the waves (that is in the companions' Appendix A). Reply only: done, line count of the draft, the number of files mapped, and any file you could not map.
