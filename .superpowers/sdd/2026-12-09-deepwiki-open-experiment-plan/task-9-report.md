# Task 9 report: brief naming, consensus, verification, unknowns, self-resolution, digest

Status: DONE

## Files
- Created `api/services/wiki/understanding/brief_naming.py`: schemas (CapVote, EntityVote/EntityItem, PurposeVote, GlossVote/GlossItem, Answer), PHRASINGS, TECH_CLAIMS, capability_items, verify_sentence, name_capabilities, name_entities, name_purpose, build_glossary, raise_unknowns, resolve_unknowns, make_digest, build_brief.
- Edited `api/services/wiki/understanding/fake.py`: added `_echo_brief_capability`, `_echo_brief_entity`, `_echo_brief_glossary` and ECHO entries `brief.capability`, `brief.entity`, `brief.purpose`, `brief.glossary`, `brief.question`. Other workers' entries left unchanged.
- Created `tests/backend/understanding/test_und_brief_naming.py` (16 tests; the brief's test bodies completed, assertions unchanged).

## Deviations and choices
- Test fixture has two entries on the Order handler, not one. With one entry, Task 8 rule 4 (FA-BRF-03) merges the lone group into "Other", so no capability gets the entity name the brief expects.
- Excerpt windows are 7-line sliding windows at every start line (label `path:a-b`), not windows centred on each line. The `docker-compose.yml:2-8` label in the brief is produced by the window starting at line 2 on a 9-line file.
- `.env*` files: the brief's pattern list includes `*.env.example`. Basenames starting with `.env` are skipped, so `.env.example` is never excerpted. Only names like `app.env.example` match that glob. Excerpts come from the snapshot, never from disk.
- Unknown ids are `unk-<kind>-<n>` with n counted per kind.
- Votes for one item run concurrently with `asyncio.gather` (Run's semaphore bounds them). FakeLLM ordering stays deterministic.
- Entity descriptions verify against refs `E<k>` (k = position in the 15-entity chunk). Each entity's own block is the only ref its sentences may cite.
- Glossary prompt uses `<term>X</term>`; the echo responder parses that form.
- Capability confidence is "confirmed" only when naming reached consensus and every kept sentence is confirmed. An empty description gives "unknown".
- Unused parameter `brief` in `capability_items` is kept to match the brief's signature.

## Test output
- `tests/backend/understanding/test_und_brief_naming.py`: 16 passed
- Full new suite `tests/backend/understanding -q`: 130 passed
- Regression set: 49 passed
- CRLF check on the three files: 0 each
