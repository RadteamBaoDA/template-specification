### Task 1: Environment, records, text utilities, repo reader

`difficulty: normal` — mechanical code with fully specified rules.
Checks covered: none directly (infrastructure); Review Focus 4, 10.

**Files:**
- Create: `api/services/wiki/understanding/__init__.py` (empty), `textutil.py`, `model.py`, `files.py`
- Test: `tests/backend/understanding/test_und_files.py`, `tests/backend/understanding/test_und_textutil.py`

**Interfaces:**
- Consumes: `api.config.iterate_files(root_dir, excluded_dirs, excluded_files, included_dirs, included_files) -> list[str]`, `api.config._should_process_file(file_path, use_inclusion, included_dirs, included_files, excluded_dirs, excluded_files) -> bool`, `api.config.configs` (`code_extensions`, `file_filters`).
- Produces (`textutil.py`):
  - `ident_words(s: str) -> list[str]` — split dotted/camel/Pascal/snake/kebab identifiers into lower-case words.
  - `text_words(s: str) -> list[str]` — `re.findall(r"\w+", s.lower())`.
  - `norm_ws(s: str) -> str` — `" ".join(s.split())`.
  - `norm_name(s: str) -> str` — `đ/Đ`→`d`, NFKD, drop combining marks, lower, collapse spaces, strip one trailing `s` from each word longer than 3 letters.
  - `stem(w: str) -> str` — lower; strip the first matching suffix of `("ing", "ed", "es", "e", "s")` if ≥ 3 letters remain.
  - `STOPWORDS: frozenset[str]` = `should when then given test it the a an for this that is be can only of to in on and or with get set has not no reject fail throw error return allow deny succeed work handle check verify ensure`.
  - `jaccard(a: set, b: set) -> float` (0.0 when both empty), `overlap(a: set, b: set) -> float` (`|a∩b|/min(|a|,|b|)`, 0.0 if either empty).
  - `bm25_scores(query: list[str], docs: list[list[str]], k1: float = 1.2, b: float = 0.75) -> list[float]` with `idf = ln((N − df + 0.5)/(df + 0.5) + 1)`.
- Produces (`model.py`, pydantic `BaseModel`s; list/dict fields default to empty):
  - `def label(path: str, a: int, b: int) -> str` → `f"{path}:{a}-{b}"`.
  - `Fact{kind: str, key: str, attrs: dict[str, Any], path: str, start: int, end: int, quote: str = "", conf: Literal["exact","inferred"] = "exact", fn: str | None = None}` with properties `id -> f"{kind}:{key}"`, `label -> label(path,start,end)`.
  - `Call{name: str, line: int}`; `Function{id: str, name: str, qualified: str, path: str, start: int, end: int, calls: list[Call]}` (`id = f"{path}::{qualified}"`, `@<start>` appended on collision).
  - `Edge{src: str, dst: str, line: int, kind: Literal["call","link"], conf: Literal["exact","inferred"]}`.
  - `KeySymbol{name: str, role: str = ""}`; `FileSummary{path, purpose: str | None, key_symbols: list[KeySymbol], side_effects: list[str], notes: str = "", sources: list[str], partial: bool = False, degraded: bool = False, chunks: int = 0}` (`sources` are labels).
  - `KeyFile{path, role}`; `Interface{name, kind, role}`; `ComponentSummary{key, purpose: str = "", responsibilities: list[str], key_files: list[KeyFile], interfaces: list[Interface], depends_on: list[str], notes: str = "", sources: list[str], degraded: bool = False}`.
  - `MainFlow{name, components: list[str]}`; `RepoSummary{purpose: str = "", domain: str = "", architecture_style: str = "", main_flows: list[MainFlow], notes: str = ""}`.
  - `Component{key, unit: str, files: list[str], loc: int = 0, fan_in: int = 0, fact_count: int = 0}`.
  - `Entry{id, kind: Literal["ui_action","endpoint","job","consumer"], fact: str, handler: str, screen: str | None = None, reach: list[str], truncated: bool = False, effects: list[str], write: bool = False, entities: dict[str, int]}`.
  - `Label{text, lang: str = "", cls: Literal["operation","thing"], score: float, origin: float, sources: list[str]}`.
  - `FileMeta{lines: int, sha256: str, kind: str, component: str, is_test: bool, skipped: str | None = None}`.
  - `Understanding{root: str, files: dict[str, FileMeta], functions: dict[str, Function], edges: list[Edge], facts: list[Fact], components: dict[str, Component], file_summaries: dict[str, FileSummary], component_summaries: dict[str, ComponentSummary], repo_summary: RepoSummary | None = None, entries: list[Entry], labels: dict[str, list[Label]], brief: Any = None, stats: dict[str, int]}` with methods `facts_of(kind: str) -> list[Fact]`, `fact(fid: str) -> Fact | None`, `fn_by_qualified(q: str) -> Function | None` (unique match on `qualified`, else None). (`brief` is typed `Any` here; Task 8 narrows it to `Brief | None`.)
- Produces (`files.py`):
  - `@dataclass class SourceFile: path: str; text: str; lines: list[str]; sha256: str; kind: str; component: str; is_test: bool; skipped: str | None = None` (`kind` ∈ `code, config, doc, i18n, skipped`).
  - `Snapshot = dict[str, SourceFile]`.
  - `EXTRA_CODE = (".sql", ".kt", ".vue")`, `CONFIG_EXT = (".json", ".yaml", ".yml", ".properties", ".xml", ".toml")`, `DOC_EXT = (".md", ".txt", ".rst")`, `I18N_RE = re.compile(r"(^|/)(i18n|locales?|lang|translations)/[^/]+\.json$|(^|/)messages[^/]*\.properties$")`, `LOCK_NAMES = {"package-lock.json","yarn.lock","pnpm-lock.yaml","poetry.lock","uv.lock","Cargo.lock","composer.lock","Pipfile.lock"}`, `MAX_BYTES = 200_000`.
  - `is_test_path(path: str) -> bool` — True if a directory part is `test`, `tests` or `__tests__`, or the file name matches `*Test.*`, `*Tests.*`, `*_test.*`, `*.spec.*`, `*.test.*`, `test_*.py`.
  - `java_package_prefixes(paths: list[str]) -> dict[str, tuple[str, ...]]`.
  - `component_of(path: str, java_prefix: dict[str, tuple[str, ...]]) -> str`.
  - `read_repo_files(root: str, *, excluded_dirs=None, excluded_files=None, included_dirs=None, included_files=None) -> Snapshot` (sorted by path).

- [ ] **Step 0: Check the environment (no code)**

Run: `.venv/Scripts/python -c "import adalflow, pytest_asyncio, tiktoken; print('ok')"`
Expected: `ok`. The virtualenv `deepwiki-open/.venv` (git-ignored) is already set up with the versions of `api/poetry.lock`; poetry is not installed on this machine. If the import fails, stop and report BLOCKED; do not install anything.
Then run the **regression** command from Global Constraints. Expected: all pass. If any fails before you changed anything, stop and report BLOCKED with the failing test names.

- [ ] **Step 1: Write the failing tests**

```python
# test_und_textutil.py
from api.services.wiki.understanding.textutil import (ident_words, text_words, norm_name, stem,
    jaccard, overlap, bm25_scores, STOPWORDS)

def test_words():
    assert ident_words("shouldRejectWhenStockEmpty") == ["should", "reject", "when", "stock", "empty"]
    assert ident_words("OrderService.approve") == ["order", "service", "approve"]
    assert ident_words("customer_name") == ["customer", "name"]
    assert ident_words("HTTPServer") == ["http", "server"]
    assert text_words("Duyệt đơn!") == ["duyệt", "đơn"]

def test_norm_and_stem():
    assert norm_name("Đơn Hàng") == "don hang"
    assert norm_name("Orders") == "order"
    assert [stem(w) for w in ["approved", "approve", "orders", "pending", "is"]] == ["approv", "approv", "order", "pend", "is"]
    assert "reject" in STOPWORDS and "stock" not in STOPWORDS

def test_similarity():
    assert jaccard(set(), set()) == 0.0
    assert jaccard({"a", "b"}, {"b", "c"}) == 1 / 3
    assert overlap({"stock", "empty"}, {"stock", "order", "insufficient"}) == 0.5
    s = bm25_scores(["stock"], [["stock", "order"], ["order"]])
    assert s[0] > 0 and s[1] == 0
```

```python
# test_und_files.py
from api.services.wiki.understanding.files import (component_of, java_package_prefixes,
    is_test_path, read_repo_files)

PATHS = ["backend/src/main/java/com/acme/order/api/OrderController.java",
         "backend/src/main/java/com/acme/order/service/OrderService.java",
         "backend/src/test/java/com/acme/order/service/OrderServiceTest.java",
         "backend/src/main/resources/db/migration/V1__orders.sql",
         "ui/src/app/orders/order-list.component.ts", "ui/src/app/app.routes.ts",
         "ui/src/assets/i18n/vi.json", "README.md",
         "api/services/wiki/tasks.py", "src/app/[owner]/[repo]/page.tsx"]

def test_component_of_paths():
    pre = java_package_prefixes(PATHS)
    assert pre == {"backend": ("com", "acme", "order")}
    assert [component_of(p, pre) for p in PATHS] == [
        "backend/api", "backend/service", "backend/service", "backend/db/migration",
        "ui/app/orders", "ui/app", "ui/assets/i18n", "(root)", "api/services", "app/[owner]"]

def test_is_test_path():
    assert is_test_path("backend/src/test/java/a/BTest.java")
    assert is_test_path("ui/src/app/x.spec.ts") and is_test_path("tests/test_a.py")
    assert not is_test_path("api/services/wiki/tasks.py")

def test_read_repo_files_edge_files(tmp_path):
    (tmp_path / "a.py").write_text("x = 1\n", encoding="utf-8")
    (tmp_path / "gbk.py").write_bytes("s = '你好'\n".encode("gbk"))
    (tmp_path / "bin.py").write_bytes(b"\x00\x01\x02abc")
    (tmp_path / "big.py").write_text("x = 1\n" * 50_000, encoding="utf-8")
    (tmp_path / ".env").write_text("SECRET=1\n", encoding="utf-8")
    (tmp_path / "package-lock.json").write_text("{}", encoding="utf-8")
    (tmp_path / "schema.sql").write_text("CREATE TABLE t (id INT);\n", encoding="utf-8")
    snap = read_repo_files(str(tmp_path))
    assert ".env" not in snap                      # never even listed
    assert "你好" in snap["gbk.py"].text
    assert snap["bin.py"].skipped == "binary" and snap["bin.py"].text == ""
    assert snap["big.py"].skipped == "too_large"
    assert snap["package-lock.json"].skipped == "lock"
    assert snap["schema.sql"].kind == "code"
    assert snap["a.py"].kind == "code" and snap["a.py"].component == "(root)"

def test_read_repo_files_crlf_and_posix(tmp_path):
    d = tmp_path / "pkg" / "sub"; d.mkdir(parents=True)
    (d / "m.py").write_bytes(b"a = 1\r\nb = 2\r\n")
    snap = read_repo_files(str(tmp_path))
    f = snap["pkg/sub/m.py"]
    assert f.lines == ["a = 1", "b = 2"] and f.component == "pkg/sub"
    assert len(f.sha256) == 64
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_textutil.py tests/backend/understanding/test_und_files.py -v -p no:cacheprovider`
Expected: FAIL with `ModuleNotFoundError`.

- [ ] **Step 3: Implement `textutil.py`, `model.py`, `files.py`**

`ident_words`: `re.findall(r"[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|\d+", s)` lower-cased. `component_of`:

```python
def component_of(path, java_prefix):
    dirs = path.split("/")[:-1]
    if "src" not in dirs:
        return "/".join(dirs[:2]) or "(root)"
    i = dirs.index("src"); unit = "/".join(dirs[:i]); rest = dirs[i + 1:]
    if rest[:1] in (["main"], ["test"]): rest = rest[1:]
    if rest[:1] in (["java"], ["kotlin"], ["scala"], ["resources"]):
        lang, rest = rest[0], rest[1:]
        pre = java_prefix.get(unit, ())
        if lang != "resources" and tuple(rest[:len(pre)]) == pre: rest = rest[len(pre):]
    return "/".join(([unit] if unit else []) + rest[:2]) or unit or "(root)"
```

`java_package_prefixes`: per unit (part before the first `src`), the longest common prefix of the directory tuples after `src/(main|test)/(java|kotlin|scala)/` over all such files. `read_repo_files`: list = `iterate_files(...)` ∪ files with `EXTRA_CODE` / `.properties` / `.xml` / `.toml` suffixes found by `Path(root).rglob("*")` and filtered with `_should_process_file` using the same exclusion lists `iterate_files` builds (copy its 12 lines of list building); before opening any file drop names that start with `.env` or end with `.env` (not listed at all); `LOCK_NAMES` → `skipped="lock"`; size > `MAX_BYTES` → `"too_large"`; NUL in the first 8 KB → `"binary"`; read bytes, decode UTF-8, else GBK with `errors="replace"` (same fallback as `api/rag/pipeline.read_all_documents`); `lines = text.splitlines()`; `sha256` of the bytes; `kind` by suffix (`I18N_RE` before `CONFIG_EXT`); `component` via `component_of` with prefixes from all listed paths; `is_test` via `is_test_path`. Skipped files keep `text=""`, `lines=[]`.

- [ ] **Step 4: Run tests to verify they pass**

Same command as Step 2. Expected: PASS.

- [ ] **Step 5: Run the full new suite**

Run the **full new suite** command. Expected: all pass.

---

