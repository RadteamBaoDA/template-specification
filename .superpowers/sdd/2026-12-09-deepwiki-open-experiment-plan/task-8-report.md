# Task 8 report: System Brief skeleton

Status: DONE_WITH_CONCERNS (deviations below, all small).

## Files
- Created `api/services/wiki/understanding/brief.py`: `capability_code`, `capability_id`, `status_field`, `build_skeleton`, plus helpers `glossary_candidates` (PC-13) and the internal rule functions (rules 1-7 each a separate function).
- Edited `api/services/wiki/understanding/model.py`: inserted Brief records (`Confidence`, `TextItem`, `Actor`, `Capability`, `BriefEntity`, `ExternalSystem`, `GlossaryEntry`, `Unknown`, `Brief`) directly above `class Understanding`; changed `Understanding.brief` from `Any` to `Brief | None`. No existing record changed. Re-read before editing; no other worker's change was present.
- Created `tests/backend/understanding/test_und_brief.py`: 13 tests (the six brief tests, completed, plus one test per clustering rule and for status, glossary/stack/units and an empty brief).

## Deviations from the brief
1. `status_field(entity, enums=frozenset())` takes an optional second argument. The brief signature has no way to know which fields are enum types; the caller passes the enum keys.
2. `capability_code`: PC-11 digits 2..9 are tried first, then 10..99, so a crowded prefix cannot raise. Marked with a `ponytail:` comment.
3. Rule 4 sends a one-entry group to Other even when it is the only group (per FA-BRF-03 wording). A test that expects a lone entry to form a capability would fail; the rule-1 test has two entries for this reason.
4. Rule 3 walks up the owner chain to the nearest owner that has a group, following the first owner at each step. The schema only has `composition` and `association` relations, so the "owning foreign key" alternative in the brief is not implemented.
5. Actor id is literal `actor-external client` (contains a space) because the brief says `actor-<lower name>`. Say if ids should be slugged.
6. Other group: basis `other`, id `cap-` + sha1("other")[:8], code `OTH`.
7. Route and component groups get `name = ""` and no code-name from an entity; Task 9 fills names. Their code is built from the last path or component segment.
8. Actors: no `device` actors (the extraction schema has no `embedded.*` kind). `User` actor is emitted only when no `auth.role` exists.
9. Confidence values: fact-derived items are `confirmed`; `User` and `External client` are `inferred`; capabilities are `unknown` until Task 9.
10. Skeleton leaves `purpose`, `domain`, `unknowns`, `digest` at their defaults (Task 9). `glossary` holds the PC-13 candidates with `meaning=""`, `source="identifiers"`, `confidence="unknown"`.
11. Capability `key_flows` = entry ids (PC-12, at most 3). The Brief has no top-level `key_flows`, as in the record list.

## Test output
- `tests/backend/understanding/test_und_brief.py`: 13 passed, 1 warning (pre-existing google.generativeai FutureWarning from the venv).
- Full new suite `tests/backend/understanding`: 85 passed, 7 warnings.
- Regression (5 files): 49 passed.
- CRLF check on `brief.py`, `test_und_brief.py`, `model.py`: 0 each.
