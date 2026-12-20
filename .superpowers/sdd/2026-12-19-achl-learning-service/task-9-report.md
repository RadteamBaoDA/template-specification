# Task 9 report: output secret and PII scan

Commit: 0288435 on achl/t9 (base 0d8a9d2). Status: DONE_WITH_CONCERNS (see Deviations).

## RED (before pii_rules.py / scan.py existed)
`.venv/Scripts/python -m unittest test_scan` -> `Ran 12 tests ... FAILED (errors=12)`: every PII test `ModuleNotFoundError: No module named 'pii_rules'`, every Scan test `JSONDecodeError: Expecting value` (scan.py missing, empty stdout).

## GREEN
`deploy/checker/.venv/Scripts/python -m unittest -v test_scan` -> Ran 12 tests, OK (3.4 s), 0 skipped.
Host system python without the packages: `OK (skipped=7)` (tests skip cleanly).
Venv: `py -3.12 -m venv deploy/checker/.venv`; installed `detect-secrets==1.5.0`, **firecrawl-anydoc 0.2.5** (Task 7 should pin `firecrawl-anydoc==0.2.5`). `.venv/`, `__pycache__/`, `*.pyc` added to `sample-code/.gitignore`, not committed.

## Measured (seed 20261219; `python scan-corpus/gen_corpus.py --report`)
Recall: 1.0000 (200/200) for every rule x lang {en, vi, ja}, 9 rules (email, url, credit_card, iban, vn_cccd, vn_phone, jp_phone, jp_my_number, jp_postal).
Hard negatives: 600 (order numbers, dates, prices, invalid Luhn/IBAN/My Number, versions, VN/JA dates and prices): clean rate 1.0000. Per-rule precision against negatives 1.0000 for all rules (0 FP each).
Secrets: 11 pattern/custom types + keyword (py, yaml) + entropy (b64 py/json, hex env) x 10 variants = 170 planted files, recall 1.0.
Entropy tuning (150 planted high-entropy vs 300 code negatives): limits pinned `base64_limit=4.5`, `hex_limit=3.0` in `.secrets.baseline-config.json`. Grid: recall 150/150 and FP 0/300 for base64 in [4.2,4.5] x hex in [2.5,3.0]; base64 4.0 gives 3 FP; base64 4.8 drops recall to 124/150; hex 3.5+ drops recall.
Corpus is generated at test time; no generated files committed.

## Interface notes for Task 7
Run `python3 /opt/checker/scan.py /check/out`; stdout is one ScanResult JSON; exit code 0 whenever JSON printed. Refusal: `{"status":"scan_failed","code":"HOSTED_OCR_FORBIDDEN","files":[]}`. Per-file failures carry `code` (NEEDS_OCR, EXTRACT_FAILED, TEXT_TOO_LARGE, BINARY_UNSUPPORTED, READ_FAILED, SECRET_SCAN_FAILED). Image must copy `scan.py pii_rules.py secrets_plugins.py .secrets.baseline-config.json` together (scan.py loads the others from its own directory) and pip-install detect-secrets==1.5.0 and firecrawl-anydoc==0.2.5.

## Deviations / choices
1. run-checks.mjs untouched, docker run skipped (controller rulings 1, 2).
2. Overall precedence: secret_blocked > scan_failed > pii_warn > clean (brief omits scan_failed; a failed file must not be masked by pii_warn/clean).
3. Binary files that are not in the doc list (images, unknown binary, NUL in first 8 KiB) -> `scan_failed` BINARY_UNSUPPORTED (cannot be scanned without OCR). Task 7/UI may want an allowlist if image outputs must pass.
4. Literal context rule: context words are shared across types, so a 12-digit number near "CCCD" is reported as both vn_cccd and jp_my_number; any checksum type also counts on context alone.
5. jp_postal: bare `NNN-NNNN` needs context; `〒NNN-NNNN` counts alone. Credit-card digit runs inside IBAN-shaped tokens are skipped.
6. `files[].path` is the relative path as in the brief (note AR-1 when Task 7 persists it). Ranges are character offsets into the extracted/read text.
7. docx image content is dropped by anydoc markdown (no base64 emitted); the entropy test uses a 400-char base64 noise paragraph instead.

## Fix round 1
Commit: see `git log achl/t9` (fix(achl): Task 9 review round 1). TDD: 8 new tests written first, RED (7 FAIL + 1 ERROR of 20); then GREEN.
Verify: `sample-code/deploy/checker/.venv/Scripts/python -m unittest discover -s sample-code/deploy/checker -p "test_scan.py"` -> Ran 21, OK, 0 skipped. `py -3.12` (no packages) -> Ran 21, OK (skipped=15), clean skips.

- I-1: every text (code, doc, any suffix) is written to a temp file `t<i><suffix>` (suffix kept only if in CODE_EXT, because KeywordDetector picks its parser by suffix; otherwise `.txt`) before detect-secrets scans it, so name filters (svg, `*.lock`, `package-lock.json`, pyc, ...) never skip. Tests `test_name_based_filters_do_not_skip` (a.svg, poetry.lock, package-lock.json, x.pyc, y.png.txt -> secret_blocked).
- I-2: `_is_code(p)`: suffix in CODE_EXT, or (not a doc suffix and (no suffix or name starts with ".")) -> `.env`, `.env.*`, `.npmrc`, `.pypirc`, `.netrc`, `Dockerfile`, extensionless run entropy plugins. Test `test_env_and_extensionless_entropy` (quoted 40-hex in .env/.env.local/.npmrc/Dockerfile/config). Confirmed RED when classification reverted to suffix-only.
- I-3: `gen_corpus.secret_hard_negatives()` (uuid, sha1, sha256, base64 data URI, spreadsheet id; 20 each, quoted in .py) + `secret_metrics()`, printed by `--report`; pinned by `test_secret_hard_negative_rates_pinned`. Limits kept (base64 4.5, hex 3.0); `tuned_on` rewritten truthfully (states sha1/sha256 FP 100%).
- I-4: `main` raises NO_OUTPUT_DIR unless `root.is_dir()` (missing path and file-as-root). Test `test_missing_root_fails_closed`.
- I-5: `test_docx_entropy_gating_non_vacuous`: same quoted 44-char b64 in q.py (must be secret_blocked) and q.docx (must not be). Confirmed it FAILS (`'secret_blocked' == 'secret_blocked'`) with ".docx" added to CODE_EXT. (My first draft used a per-char re-seeded RNG yielding a constant string; fixed in-test.)
- M-2: `pii_rules.dedupe` (same-type overlapping ranges dropped) applied to PII and secret findings; OpenAI regex `sk-(?!ant-)`. Tests `test_dedupe_and_same_digit`, `test_dedupe_anthropic_single_finding`.
- M-3: all-same-digit rejected for credit_card / jp_my_number / vn_cccd (asserted in the same test).
- M-5: doc extraction pre-checks `st_size` > 50 MiB -> `TOO_LARGE`. Test `test_oversize_document_too_large` (50 MiB+1 sparse .pdf).
- M-6: pattern plugins + PII run on the relative path; on any hit `path` becomes `<redacted-name-n>`, status raised (secret_blocked / pii_warn), findings appended (type/count/ranges over the name only). If the name scan itself errors -> a `name_scan_failed` finding in the name (never silently clean is not guaranteed there beyond redaction; it redacts the name and stays whatever content status says). Test `test_secret_and_pii_in_file_name` (key and email not in stdout).

### Updated measurements (seed 20261219, `gen_corpus.py --report`)
PII recall: 1.0000 (200/200) for each of 9 rules x {en, vi, ja}. PII precision vs 600 hard negatives: 1.0000, 0 FP per rule; clean rate 1.0000.
Secret recall: 160/160 (earlier report said 170; correct count is 16 files x 10). Entropy tuning grid unchanged (150/150 recall, 0/300 code-negative FP for base64 in [4.2,4.5], hex in [2.5,3.0]).
Secret FP per hard-negative class (quoted, in .py): uuid 0/20, data URI 0/20, spreadsheet id 0/20, sha1 20/20, sha256 20/20.
Final pinned limits: base64_limit=4.5, hex_limit=3.0. Hex hashes are indistinguishable from random 40-hex secrets by entropy, so they are blocked (fail closed); owner decision if an allowlist/context rule is wanted.

## Fix round 2

**R-1 correction:** in "Fix round 1", a `name_scan_failed` finding does NOT keep the content status: it yields `secret_blocked` (scan.py name_sec branch). Behaviour unchanged (fail-closed).

**C-1 (locale false-clean) fixed.** detect-secrets reads with the locale encoding and silently skips undecodable files.
- `scan.py` `_ensure_utf8()`: if `not sys.flags.utf8_mode`, re-runs itself via `subprocess.call([python, -X utf8, (-I), scan.py, args])` and exits with its code (subprocess, not execv: execv does not replace the process on Windows).
- Fail closed: `scan_text` raises `DECODE_FAILED` (caught -> `scan_failed` / `name_scan_failed` -> `secret_blocked`) if called outside UTF-8 mode, so in-process use can never silently skip.
- Tests: `test_non_ascii_text_with_key_blocked_under_host_locale` (JP .txt, VI .txt, JP .py via CLI, default host locale); `test_forced_non_utf8_env_still_blocked` (PYTHONUTF8=0, LANG/LC_ALL=C, no -I). `test_secret_hard_negative_rates_pinned` now computes metrics in a `-X utf8` child.
- RED (before fix, Windows cp1252 host): `AssertionError: 'clean' != 'secret_blocked' : jp.txt`.
- GREEN: venv `Ran 23 tests ... OK` (0 skipped); `py -3.12` `Ran 23 tests ... OK (skipped=17)`.
