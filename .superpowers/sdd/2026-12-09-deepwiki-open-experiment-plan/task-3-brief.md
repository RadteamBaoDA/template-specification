### Task 3: Plain-code parsers

`difficulty: normal` — regex parsers with given patterns.
Checks covered: inputs for AC-70 (i18n labels), AC-79 (test names); FA App. A "i18n files, test names and route tables are parsed by plain code".

**Files:**
- Create: `api/services/wiki/understanding/parsers.py`
- Test: `tests/backend/understanding/test_und_parsers.py`

**Interfaces:**
- Consumes: `SourceFile`, `Snapshot`, `Fact` (Task 1), `ident_words`.
- Produces:
  - `parse_i18n(f: SourceFile) -> list[Fact]` — kind `ui.text`, key `f"{path}:{flat_key}"`, attrs `{text, lang, key: flat_key, role: "label"}`; JSON nested keys joined by `.`; `lang` = file stem (`vi.json` → `vi`; `messages_en.properties` → `en`; `messages.properties` → `default`); start = end = first line (after the previous match) containing `"<last key segment>"` (JSON) or `<key>=` (properties); quote = that line stripped.
  - `parse_tests(f: SourceFile) -> list[Fact]` — kind `test.case`, key `f"{path}:{name}"`, attrs `{name, suite, kind, words, calls, given, when, then}`; JUnit/C#/Kotlin: a line with `@Test`/`[Fact]`/`[Test]` followed within 3 lines by `(?:void|fun|Task)\s+(\w+)\s*\(`, suite from the nearest preceding `class (\w+)`; Jest/Jasmine/Mocha: `\b(?:it|test)\(\s*['"`](.+?)['"`]`, suite from the nearest preceding `describe\(\s*['"`](.+?)['"`]`; pytest: `^\s*(?:async\s+)?def\s+(test_\w+)\s*\(`, suite from the enclosing `class (Test\w+)`; Go: `^func\s+(Test\w+)\(`. `kind` = `e2e` if the path contains `e2e`, `cypress` or `playwright`; `integration` if it contains `integration`; else `unit`. `words` = `ident_words(name)` (for Jest names `text_words`). `calls` = list of `[recv, method]` from `(\w+)\.(\w+)\(` in the test body (from the name line to the next test start or EOF). `given/when/then` = the words after those markers in `words`, else `""`. `targets` is filled later (Task 5).
  - `parse_spring_routes(f) -> list[Fact]` — class prefix `@RequestMapping\(\s*(?:value\s*=\s*|path\s*=\s*)?"([^"]*)"`; method annotation `@(Get|Post|Put|Delete|Patch)Mapping(?:\(\s*(?:value\s*=\s*|path\s*=\s*)?"([^"]*)"[^)]*\))?`; handler = first `\s(\w+)\s*\(` on a non-annotation line within the next 5 lines; class name from `class (\w+)`. Kind `contract.http.provides`, key `f"{METHOD} {path}"` (path = prefix + sub, leading `/`, `//`→`/`, trailing `/` dropped unless root), attrs `{method, path, handler: f"{Class}.{method}", framework: "spring"}`, start = annotation line, end = handler line.
  - `parse_fastapi_routes(f) -> list[Fact]` — `APIRouter\(\s*prefix\s*=\s*["']([^"']*)` for the prefix; `@\w+\.(get|post|put|delete|patch)\(\s*["']([^"']+)["']`; handler = next `(?:async\s+)?def (\w+)`; attrs `handler` = function name, `framework: "fastapi"`.
  - `parse_angular_routes(f) -> list[Fact]` — files containing `Routes`; `\{\s*path:\s*'([^']*)'\s*,\s*(?:component:\s*(\w+)|redirectTo:\s*'([^']*)')`; kind `ui.route`, key = `"/" + path` (`""` → `"/"`), attrs `{path, component?, redirect_to?}` (`redirect_to` with leading `/`).
  - `parse_next_routes(f) -> list[Fact]` — files named `page.tsx|page.jsx|page.ts|page.js` under an `app/` dir; key = `"/" + "/".join(parts after "app")` (root → `"/"`); attrs `{path, file}`; start = end = 1; quote = first non-empty line.
  - `parse_doc(f) -> list[Fact]` — kind `doc.existing`, key = path, attrs `{kind: "readme" if name starts with README (case-insensitive) else "docs", title: first heading text, headings: all `#`-heading texts}`.
  - `run_parsers(snap: Snapshot) -> list[Fact]` — `i18n` → `parse_i18n`; `is_test` → `parse_tests` only; `doc` → `parse_doc`; `.java/.kt` → spring; `.py` → fastapi; `.ts` → angular; `page.*` → next. Skipped files → nothing.

- [ ] **Step 1: Write the failing tests** (inline fixture strings; build `SourceFile` with a helper `sf(path, text)` that sets `lines=text.splitlines()`, `kind` from the suffix, `is_test` from `is_test_path`).

```python
def test_i18n_json():
    facts = parse_i18n(sf("ui/src/assets/i18n/vi.json",
        '{\n  "ORDER": {\n    "SEARCH": "Tìm kiếm",\n    "APPROVE": "Duyệt đơn"\n  }\n}\n'))
    f = {x.attrs["key"]: x for x in facts}["ORDER.APPROVE"]
    assert (f.kind, f.key, f.attrs["text"], f.attrs["lang"], f.start) == (
        "ui.text", "ui/src/assets/i18n/vi.json:ORDER.APPROVE", "Duyệt đơn", "vi", 4)
    assert f.quote == '"APPROVE": "Duyệt đơn"'

def test_properties():
    f = parse_i18n(sf("src/main/resources/messages_en.properties", "order.approve=Approve\n"))[0]
    assert (f.attrs["key"], f.attrs["text"], f.attrs["lang"]) == ("order.approve", "Approve", "en")

JUNIT = """class OrderServiceTest {
    @Test
    void shouldRejectWhenStockEmpty() {
        assertThrows(IllegalStateException.class, () -> orderService.approve(1L));
    }
}
"""
def test_junit():
    f = parse_tests(sf("backend/src/test/java/a/OrderServiceTest.java", JUNIT))[0]
    assert f.attrs["name"] == "shouldRejectWhenStockEmpty" and f.attrs["suite"] == "OrderServiceTest"
    assert f.attrs["words"] == ["should", "reject", "when", "stock", "empty"]
    assert ["orderService", "approve"] in f.attrs["calls"] and f.attrs["kind"] == "unit"

def test_jest_and_pytest():
    j = parse_tests(sf("ui/src/a.spec.ts", "describe('OrderService', () => {\n  it('rejects when stock is empty', () => {});\n});\n"))[0]
    assert (j.attrs["name"], j.attrs["suite"]) == ("rejects when stock is empty", "OrderService")
    p = parse_tests(sf("tests/test_o.py", "class TestOrders:\n    def test_approve_pending_order(self):\n        pass\n"))[0]
    assert (p.attrs["name"], p.attrs["suite"]) == ("test_approve_pending_order", "TestOrders")

def test_spring_routes():
    text = FIXTURE_CONTROLLER  # paste the OrderController.java text from Task 10 into the test module
    facts = parse_spring_routes(sf("backend/src/main/java/com/acme/order/api/OrderController.java", text))
    assert [(f.key, f.attrs["handler"]) for f in facts] == [
        ("GET /api/orders", "OrderController.list"), ("POST /api/orders", "OrderController.create"),
        ("POST /api/orders/{id}/approve", "OrderController.approve")]

def test_fastapi_routes():
    text = 'router = APIRouter(prefix="/wiki")\n\n@router.post("/tasks")\nasync def submit_wiki_task(r):\n    pass\n@router.get("/api/wiki_cache", response_model=X)\nasync def read_wiki():\n    pass\n'
    assert [(f.key, f.attrs["handler"]) for f in parse_fastapi_routes(sf("api/routers/wiki.py", text))] == [
        ("POST /wiki/tasks", "submit_wiki_task"), ("GET /wiki/api/wiki_cache", "read_wiki")]

def test_angular_and_next_routes():
    a = parse_angular_routes(sf("ui/src/app/app.routes.ts", FIXTURE_ROUTES))  # app.routes.ts text from Task 10
    assert [(f.key, f.attrs.get("component"), f.attrs.get("redirect_to")) for f in a] == [
        ("/", None, "/orders"), ("/orders", "OrderListComponent", None),
        ("/orders/new", "OrderCreateComponent", None), ("/orders/:id", "OrderDetailComponent", None)]
    assert parse_next_routes(sf("src/app/[owner]/[repo]/page.tsx", "'use client';\n"))[0].key == "/[owner]/[repo]"
    assert parse_next_routes(sf("src/app/page.tsx", "x\n"))[0].key == "/"

def test_doc():
    f = parse_doc(sf("README.md", "# Order App\n\ntext\n\n## Modules\n\n## Build\n"))[0]
    assert (f.attrs["kind"], f.attrs["title"], f.attrs["headings"]) == ("readme", "Order App", ["Order App", "Modules", "Build"])
```

(The FastAPI router prefix applies to every route of the file, hence `/wiki/api/wiki_cache`.)

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_parsers.py -v -p no:cacheprovider` → FAIL.
- [ ] **Step 3: Implement `parsers.py`** with the regexes above; facts `conf="exact"`.
- [ ] **Step 4: Run to verify pass.** Expected: PASS.
- [ ] **Step 5: Run the full new suite.**

---

