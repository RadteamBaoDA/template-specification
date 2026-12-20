### Task 9: Output secret and PII scan

**Files:**
- Create:
  - `deploy/checker/scan.py`, `deploy/checker/pii_rules.py`, `deploy/checker/secrets_plugins.py`, `deploy/checker/.secrets.baseline-config.json`
  - `deploy/checker/scan-corpus/gen_corpus.py`, `deploy/checker/test_scan.py`
- Modify: `deploy/checker/run-checks.mjs` (call `python3 /opt/checker/scan.py /check/out` and put its JSON in `scan`)

**Interfaces:**
- `scan.py <dir>` prints `ScanResult = {status: "clean"|"pii_warn"|"secret_blocked"|"scan_failed"; files: [{path; status; findings: [{type; count; ranges: [[start,end]], lang}]}]; versions: {detectSecrets; anydoc; rules}}`.
  - Matched values are never printed.
  - It refuses to start (status `scan_failed`, code `HOSTED_OCR_FORBIDDEN`) if `FIRECRAWL_API_KEY` or `FIRECRAWL_API_URL` is set.
  - Extraction uses `anydoc.to_markdown(path)` for docx, xlsx, pptx, od*, rtf, epub, csv and pdf, and never `ocr="hosted"`. Text and code files are read directly. `NeedsOcr`, any extraction error, or text over 50 MiB gives `scan_failed`.
  - Secrets: `detect-secrets` (`SecretsCollection` + `transient_settings`) runs the AWS, PrivateKey, JWT, GitHub, Slack, Stripe, BasicAuth, AzureStorage and Keyword plugins. Custom regex plugins: `OpenAIKey` `sk-[A-Za-z0-9_-]{20,}`, `AnthropicKey` `sk-ant-[A-Za-z0-9_-]{20,}`, `GoogleApiKey` `AIza[0-9A-Za-z_-]{35}`. The entropy plugins run only on raw code and config extensions.
  - Precedence: any secret gives `secret_blocked`, else any PII gives `pii_warn`, else `clean`.
- `pii_rules.py` (stdlib):
  - `find_pii(text: str) -> list[Finding]` with `Finding = (type, start, end, lang)`.
  - Types: `email`, `url`, `credit_card` (Luhn), `iban` (mod 97), `vn_cccd`, `vn_phone`, `jp_phone`, `jp_my_number`, `jp_postal`.
    - `vn_cccd` is 12 digits with a province prefix 001–096.
    - `jp_my_number` is 12 digits with the official check digit: weights 6,5,4,3,2,7,6,5,4,3,2 over the first 11 digits from the left; `r = sum % 11`; `check = 0 if r ≤ 1 else 11 − r`.
    - `jp_postal` is `〒?\d{3}-\d{4}`.
  - A number-only match counts only when its checksum passes, or when a context word is on the same line or the previous line.
  - Context words:
    - en: `ID number`, `phone`, `tel`, `card`, `IBAN`.
    - vi: `CCCD`, `căn cước`, `CMND`, `số điện thoại`, `SĐT`.
    - ja: `マイナンバー`, `個人番号`, `電話`, `郵便番号`.
  - `lang_of(paragraph) -> "ja"|"vi"|"en"`. Hiragana, Katakana or CJK gives `ja`; Vietnamese letters (ăâđêôơư or combining tone marks) give `vi`; otherwise `en`.

- [ ] **Step 1: Write the corpus generator and the failing test** `test_scan.py` (stdlib `unittest`; `detect-secrets` and `anydoc` tests are skipped on the host if the packages are absent).
  - `test_pii_recall_per_rule_and_lang`: ≥ 0.99 on positives, 200 per rule × language, each with a valid checksum or context.
  - `test_pii_precision_hard_negatives`: ≥ 0.95 on order numbers, dates, prices and invalid checksums without context.
  - `test_every_planted_secret_found`: recall 1.0.
  - `test_no_matched_value_in_output`: no planted value appears in the JSON.
  - `test_hosted_ocr_env_refuses`.
  - `test_scanned_pdf_is_scan_failed`.
  - `test_entropy_not_run_on_extracted_docs`: a base64 image in a docx is not a secret.
- [ ] **Step 2: Run** `py -3.12 -m unittest deploy/checker/test_scan.py -v`. Expected: FAIL.
- [ ] **Step 3: Implement.** Tune `base64_limit` and `hex_limit` on the corpus, then pin them in the config file.
- [ ] **Step 4: Run** on the host. Then run the full suite in the image: `docker run --rm --network none agent-sample-checker:local python3 -m unittest /opt/checker/test_scan.py`. Expected: PASS. Record the measured precision and recall per rule and language for the README (Task 18).
- [ ] **Step 5: Commit** `feat(achl): rule-based secret and PII output scan`.

