# Task 17 report: validation and repair (A9)

Status: DONE

## Files

- Created `api/services/wiki/understanding/validate.py`.
- Edited `api/services/wiki/understanding/fake.py`: added `_echo_repair` and the `"repair"` entry in `ECHO`. The file changed on disk during the task (another worker), so I re-read it before editing and added only my entries.
- Created `tests/backend/understanding/test_und_validate.py` (8 tests: the 7 from the brief, with the `...` bodies completed, plus `test_strip_fact_markers_and_sections`).

## Deviations and decisions

- `depth` is accepted by `validate_page` and unused. The brief names no depth-dependent rule.
- `missing_sections(md, page, language)` takes `language` and does not use it. Outline titles are English and nothing translates them in this stage.
- `write_missing` is typed as `Callable[[OutlineSection], Awaitable[str]]`. The caller passes it (for example, a partial of `write_section`). `validate.py` does not import `write_section`.
- Removing a citation from a `Sources:` line rebuilds the line from the kept citations with `", "` separators. Any non-citation text on that same line is dropped. A bracket form `[Sources: a, b]()` is rebuilt the same way.
- Removing a prose citation (link, bare, or whole-file) leaves its surrounding spaces, so a double space can remain. This matches the `strip_fact_markers` test, which expects `"B  C."`.
- A repaired or written section keeps its original H2 title. Any heading the model writes is dropped and the body is kept. This keeps the heading set stable so missing-section checks do not re-fire.
- A section with only table lines is exempt from the zero-citation rule (code-built tables). The preamble before the first H2 is not repaired.
- Failing Mermaid blocks are replaced after the repair round as a ```` ```text ```` block plus the note line. They do not add an entry to `issues`.
- `issues` gets `missing_section:<title>`, `no_citation_section:<title>` (still failing after the round) and `short_page` (length only, never repaired).

## Test output

```
.venv/Scripts/python -m pytest tests/backend/understanding/test_und_validate.py -v -p no:cacheprovider
8 passed, 5 warnings in 3.08s

.venv/Scripts/python -m pytest tests/backend/understanding -q -p no:cacheprovider
138 passed, 21 warnings in 3.88s
```

The warnings are the "marked with asyncio but not async" notices from the module-level `pytestmark` applied to sync tests. The other test modules in the folder produce the same warnings.

CRLF check: `validate.py`, `test_und_validate.py` and `fake.py` each contain 0 carriage returns.
