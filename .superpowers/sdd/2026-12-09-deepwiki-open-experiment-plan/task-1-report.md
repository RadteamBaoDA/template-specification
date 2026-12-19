# Task 1 report: environment, records, text utilities, repo reader

Status: DONE

## Files created (all under `deepwiki-open/`)

- `api/services/wiki/understanding/__init__.py` (empty)
- `api/services/wiki/understanding/textutil.py`: ident_words, text_words, norm_ws, norm_name, stem, STOPWORDS, jaccard, overlap, bm25_scores
- `api/services/wiki/understanding/model.py`: label() and the pydantic records from the brief (Fact, Call, Function, Edge, KeySymbol, FileSummary, KeyFile, Interface, ComponentSummary, MainFlow, RepoSummary, Component, Entry, Label, FileMeta, Understanding with facts_of / fact / fn_by_qualified)
- `api/services/wiki/understanding/files.py`: SourceFile, Snapshot, EXTRA_CODE, CONFIG_EXT, DOC_EXT, I18N_RE, LOCK_NAMES, MAX_BYTES, is_test_path, java_package_prefixes, component_of, read_repo_files
- `tests/backend/understanding/test_und_textutil.py` (as given in the brief)
- `tests/backend/understanding/test_und_files.py` (as given in the brief)

Tests were written first and failed at collection (ModuleNotFoundError) before implementation.

## Deviations and notes

1. Line endings: the first write produced CRLF; converted all six new files to LF (verified with `tr -cd '\r' | wc -c` = 0, no BOM).
2. Skipped files get `kind="skipped"` (the brief's kind enum includes it), and their `sha256` is still computed by streaming the file, so no file content is held in memory for lock or oversized files.
3. `.env*` filter is applied explicitly in `read_repo_files` (names starting or ending with `.env`), in addition to the fact that iterate_files never lists them (suffix not in code/doc extensions).
4. The brief's `read_repo_files` extra-suffix scan uses `Path.rglob` plus `_should_process_file`, as specified; no other change.
5. Full-suite run (`tests/backend/understanding`) reports 8 passed: 7 from this task plus `test_und_fixture.py` from the other worker, which was ignored as instructed.
6. Regression command (Step 0, before any change): 49 passed.

## Final test output (tail, Task 1 tests only)

```
tests/backend/understanding/test_und_textutil.py::test_words PASSED
tests/backend/understanding/test_und_textutil.py::test_norm_and_stem PASSED
tests/backend/understanding/test_und_textutil.py::test_similarity PASSED
tests/backend/understanding/test_und_files.py::test_component_of_paths PASSED
tests/backend/understanding/test_und_files.py::test_is_test_path PASSED
tests/backend/understanding/test_und_files.py::test_read_repo_files_edge_files PASSED
tests/backend/understanding/test_und_files.py::test_read_repo_files_crlf_and_posix PASSED
======================== 7 passed, 1 warning in 3.09s =========================
```

No changes to the six protected files, no git write operations, no installs, no `.env*` files opened.
