### Task 25: Evaluation runner — both engines on the fixture and on deepwiki-open

`difficulty: hard` — orchestrates real runs, v1 instrumentation and metrics.
Checks covered: G1–G4, H1–H3; GA/FA App. A end-to-end runs; Review Focus 9.

**Files:**
- Create: `api/services/wiki/understanding/evaluate.py`
- Test: `tests/backend/understanding/test_und_evaluate.py`

**Interfaces:**
- Consumes: `generate_v2` (Task 18), `generate_functional` (Task 23), `GeneratorLLM`, `Run`, `Settings`, `tok`; `parse_citations`, `check` (Task 17); `read_repo_files`; for v1: `api.services.wiki.tasks.generate_repo_wiki`, `WikiTask`, `WikiTaskRequest`, and the module attributes `api.services.wiki.tasks._save` and `api.services.research.prompt_builder` (patched for the run, restored after); `api.utils.deepwiki_root`.
- Produces:
  - CLI: `.venv/Scripts/python -m api.services.wiki.understanding.evaluate [--targets fixture,self] [--engines v1,v2,functional] [--provider P] [--model M] [--context-window N] [--language en] [--out DIR]`.
  - `async def main(argv: list[str] | None = None, *, llm_factory: Callable[[], LLM] | None = None) -> int` and `if __name__ == "__main__": sys.exit(asyncio.run(main()))`.
  - Preflight: `Run.call("Reply with the word OK.", step="preflight")` with a 60 s `asyncio.wait_for`; exception, timeout or empty answer → print exactly `model not reachable` (plus the exception class name, never config values) to stderr and return 2. `--context-window` below 16384 → print `context_too_small` and return 2.
  - Targets: `fixture` = `tests/fixtures/order_app` (golden available); `self` = the clone root with `excluded_dirs` adding `fixtures`.
  - Runs per target: v1 (local `WikiTaskRequest(type="local", repo_url=<abs path>, owner="eval", repo=<name>, comprehensive=True, language)`; `_save` patched to capture pages; `prompt_builder` wrapped to record `tok(prompt)` per call and the output via the returned text of `research_chat`; failures recorded as `{"error": "<class>: <message>"}` and the evaluation continues), v2 concise, v2 comprehensive, v2 comprehensive with `Settings.with_budget("writer", 10000)` (G3), v2 comprehensive with `readme=False` (G1), functional comprehensive. Each run uses a fresh `Run` (so meters are per run) and `default_branch="main"`.
  - Metrics (`report.json`, per target and run):
    - G1: `components_covered` = share of components that are a page scope or a node of the Architecture component diagram; `endpoint_groups_covered` = share of endpoint groups (first two path segments of `contract.http.provides` keys) named in some page's facts or content; for the README-less run too;
    - G2: v2 `citations_raw` and `citations_final` (`valid/total`, `grounded/total`); v1 `valid/total` of `parse_citations` over its pages against the snapshot (grounded is not defined for v1);
    - G3: largest prompt per step (`meter.summary()[step]["max_in"]`) and pages completed vs planned in the 10K run;
    - G4: per depth: page count, section count, component page count, H2 per page (max), diagrams per page (max);
    - H1 (fixture only): capability precision/recall against `GOLDEN["capabilities"]` matched by primary entity; `removed_sentences`;
    - H2 (fixture only): step accuracy = share of golden steps (type + listed slots, in order) found in the model; exception accuracy likewise; `templates_used / (steps + exceptions)`;
    - H3: largest prompt and output per step; calls per file (`extract` calls / extracted files) and per use case (`uc.phrase` calls / use cases);
    - token/call totals per run (`meter.totals()`), wall time.
  - Output: `--out` default `os.path.join(deepwiki_root(), "wikicache", "experiment", time.strftime("%Y%m%d-%H%M%S"))` (PC-28); writes `report.json`, `report.md` (one table per target with the engines side by side, then G1–G4 and H1–H3), and one `<target>_<run>.json` `WikiCacheData` dump per run (repo token `None`); prints the output directory.

- [ ] **Step 1: Write the failing tests**

```python
async def test_eval_model_not_reachable(capsys, tmp_path):              # Review Focus 9
    class Down:
        async def __call__(self, prompt, *, step, temperature=None, max_tokens=None):
            raise ConnectionError("refused")
    code = await main(["--targets", "fixture", "--engines", "v2", "--out", str(tmp_path)], llm_factory=Down)
    assert code == 2 and "model not reachable" in capsys.readouterr().err

async def test_eval_fixture_with_fake(tmp_path):
    code = await main(["--targets", "fixture", "--engines", "v2,functional", "--language", "vi", "--out", str(tmp_path)],
                      llm_factory=fixture_fake)
    rep = json.loads((tmp_path / "report.json").read_text(encoding="utf-8"))
    fx = rep["fixture"]
    assert code == 0 and set(fx) >= {"v2_concise", "v2_comprehensive", "v2_g3", "v2_no_readme", "functional"}
    assert fx["functional"]["H1"]["recall"] == fx["functional"]["H1"]["precision"] == 1.0
    assert fx["functional"]["H2"]["step_accuracy"] == 1.0 and fx["functional"]["H2"]["exception_accuracy"] == 1.0
    assert fx["v2_comprehensive"]["G1"]["components_covered"] == 1.0
    assert fx["v2_g3"]["G3"]["pages_completed"] == fx["v2_g3"]["G3"]["pages_planned"]
    assert (tmp_path / "report.md").exists() and (tmp_path / "fixture_functional.json").exists()

async def test_eval_context_too_small(capsys, tmp_path):
    assert await main(["--context-window", "8192", "--out", str(tmp_path)], llm_factory=fixture_fake) == 2
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_evaluate.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `evaluate.py`.** Never print request tokens, `.env` values or generator config values.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite**, then the regression command, then `node --test "tests/frontend/*.test.mjs"`.

**How to run the real experiment (after all tasks):** from the clone root, with the provider configured as deepwiki-open already uses it: `.venv/Scripts/python -m api.services.wiki.understanding.evaluate --targets fixture,self --engines v1,v2,functional --language en`. It prints the output directory; read `report.md`. With no reachable model it prints `model not reachable` and exits 2; the unit tests do not need a model. The v1 run needs deepwiki-open's embedder (it builds the RAG index); if that fails, the report shows the v1 error and the other runs still complete.

---

## Open issues for the algorithm author — answered

Answered by the algorithm author in FA v1.1 and GA v1.1 (2026-12-09). Tasks follow the specs and the PC list above.

| # | Issue | Answer |
|---|---|---|
| 1 | FA-TST-02 measure | Overlap coefficient ≥ 0.5 on stemmed words minus stop words; each test marks only its best scenario; a negative-word test never marks the main scenario (FA-TST-02 v1.1, PC-23, Task 21) |
| 2 | Status guards | No step: precondition + exception (FA-UC-04 row 3 v1.1, PC-20) |
| 3 | Events on one line | Ordered by step type number; facts before calls of the same line (FA-UC-04 v1.1, PC-20) |
| 4 | Label top 3 | Ranked by origin, then score, then text; the identifier label takes no place (FA-LBL-05 v1.1, Task 7 rule 6) |
| 5 | A9 citations | Invalid and ungrounded citations are both removed and counted (GA §10 v1.1, PC-18) |
| 6 | Glossary slot | Counted in the budget, dropped after A4 (GA App. A v1.1, PC-15) |
| 7 | Permission matrix | Section of System Overview in the experiment (FA App. A rule 3, PC-24) |
| 8 | Confidence of grounded facts | `exact` in the experiment; H1 read with that caveat (FA App. A rule 1, PC-4) |
| 9 | Small files | Every code file with ≥ 3 non-blank lines gets the extraction call (FA App. A rule 2, PC-2, Task 4) |
| 10 | Query use case ids | Commands first by handler name, then queries by screen key (FA-UC-02 v1.1, PC-21) |
| 11 | Rule numbering | Class, source kind, merge key; plain guards are class `validation` (FA-RUL-03, 05 v1.1, PC-22) |
| 12 | Validations "in reach" | Validations whose target is an input of the use case (FA-UC-05 v1.1, PC-21) |
| 13 | Cache key | Accepted for the experiment (FA App. A rule 4, PC-26); the product keys its store by run and profile |
