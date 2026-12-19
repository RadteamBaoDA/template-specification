### Task 11: Canned extraction, fixture fake LLM, stage-1 orchestrator and golden test

`difficulty: hard` — joins Tasks 1–9; failures need tracing across modules.
Checks covered: AC-70 (fixture), H1 inputs, FA App. A "end-to-end on the fixture" (stage-1 part).

**Files:**
- Create: `api/services/wiki/understanding/understand.py`, `tests/fixtures/order_app.extraction.json`, `tests/backend/understanding/fixture_llm.py`
- Test: `tests/backend/understanding/test_und_understand.py`

**Interfaces:**
- Consumes: every stage-1 module.
- Produces:
  - `async def understand(root: str, run: Run, *, filters: dict | None = None, readme: bool = True) -> tuple[Understanding, Snapshot]` — order: `read_repo_files(root, **(filters or {}))`; if not `readme`, drop snapshot files whose name starts with `README` (case-insensitive); `run_parsers`; `extract_all`; merge facts (an LLM `contract.http.provides` with the key of a parser fact is dropped); functions dict by id; `assign_functions` on all facts; `bind_templates`; `resolve_calls`; `link_http`; `resolve_test_targets`; `fan_in`; `find_entries(max_depth=settings.flows_max_depth)`; `build_components`; file summaries; `summarize_components`; `summarize_repo` (README = first root file named README*, `""` when absent); `compute_labels(language=settings.language)`; `build_brief`. `u.stats` = union of all stats dicts plus counts `files, functions, facts, edges, entries`.
  - `tests/fixtures/order_app.extraction.json` — map path → `{purpose, key_symbols, functions: [{q, from, len, calls: [[name, anchor]]}], facts: [{kind, key, attrs, quote, len?}]}` (content below).
  - `fixture_llm.py`:
    - `FIXTURES = Path(__file__).parents[2] / "fixtures"`, `FIXTURE_ROOT = str(FIXTURES / "order_app")`, `GOLDEN`, `CANNED` (loaded JSON).
    - `materialize(entry: dict, lines: list[str]) -> dict` — `Extraction`-shaped dict: function `start` = 1-based index of the first line containing `from`, `end = start + len − 1`, `name = q.split(".")[-1]`, `qualified = q`, each call `line` = first line in `[start, end]` containing its anchor; fact `start` = first line containing `quote`, `end = start + len − 1` (`len` default 1). A missing anchor raises `AssertionError(f"anchor not found: {anchor}")`.
    - `extract_responder(prompt: str) -> str` — reads `path` and `lines="a-b"` from the `<file …>` tag, loads that file from `FIXTURE_ROOT`, returns `json.dumps(materialize(CANNED[path], lines))` keeping only functions/facts whose `start` lies in `[a, b]`; a path not in `CANNED` → `{"purpose": null, "functions": [], "facts": []}`.
    - `fixture_fake(**script) -> FakeLLM` = `FakeLLM({"extract": extract_responder, **script}, echo=True)`.
    - `async fixture_understanding(settings: Settings | None = None, **kw) -> tuple[Understanding, Snapshot, Run]` — `Run.create(fixture_fake(), settings or Settings(language="vi"))`, then `understand(FIXTURE_ROOT, run, **kw)`.
    - `q(u: Understanding, fid: str) -> str` — function id → qualified name.

`tests/fixtures/order_app.extraction.json` (exact content):
```json
{
  "ui/src/app/app.routes.ts": {"purpose": "Defines the routes of the order screens.", "key_symbols": [{"name": "routes", "role": "route table"}], "functions": [], "facts": []},
  "ui/src/app/orders/order-list.component.ts": {"purpose": "Order list screen with keyword search.", "key_symbols": [{"name": "search", "role": "loads orders"}],
    "functions": [
      {"q": "OrderListComponent.ngOnInit", "from": "ngOnInit(): void {", "len": 3, "calls": [["this.search", "this.search()"]]},
      {"q": "OrderListComponent.search", "from": "search(): void {", "len": 3, "calls": [["OrderApiService.list", "this.orderApi.list"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderListComponent", "attrs": {"template": "./order-list.component.html", "title_key": "ORDER.LIST_TITLE"}, "quote": "templateUrl: './order-list.component.html',"}]},
  "ui/src/app/orders/order-list.component.html": {"purpose": "Template of the order list screen.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "list-title", "attrs": {"key": "ORDER.LIST_TITLE", "role": "title"}, "quote": "<h2>{{ 'ORDER.LIST_TITLE' | translate }}</h2>"},
      {"kind": "ui.action", "key": "search", "attrs": {"handler": "search", "label_key": "ORDER.SEARCH"}, "quote": "<button (click)=\"search()\">"},
      {"kind": "ui.navigation", "key": "list-to-create", "attrs": {"to": "/orders/new"}, "quote": "<a routerLink=\"/orders/new\">"},
      {"kind": "ui.navigation", "key": "list-to-detail", "attrs": {"to": "/orders/:id"}, "quote": "[routerLink]=\"['/orders', o.id]\""}]},
  "ui/src/app/orders/order-create.component.ts": {"purpose": "Order creation form.", "key_symbols": [{"name": "submit", "role": "creates the order"}],
    "functions": [
      {"q": "OrderCreateComponent.submit", "from": "submit(): void {", "len": 9, "calls": [["OrderApiService.create", "this.orderApi.create"], ["ToastService.success", "this.toast.success"], ["Router.navigate", "this.router.navigate"], ["ToastService.error", "this.toast.error"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderCreateComponent", "attrs": {"template": "./order-create.component.html", "title_key": "ORDER.CREATE_TITLE"}, "quote": "templateUrl: './order-create.component.html',"},
      {"kind": "rule.validation", "key": "ui:customerName.required", "attrs": {"target": "customerName", "constraint": "required", "layer": "ui"}, "quote": "customerName: ['', [Validators.required, Validators.maxLength(50)]],"},
      {"kind": "rule.validation", "key": "ui:customerName.max_length", "attrs": {"target": "customerName", "constraint": "max_length", "value": 50, "layer": "ui"}, "quote": "customerName: ['', [Validators.required, Validators.maxLength(50)]],"},
      {"kind": "ui.message", "key": "ORDER.CREATED_OK", "attrs": {"key": "ORDER.CREATED_OK", "severity": "success"}, "quote": "this.toast.success('ORDER.CREATED_OK');"},
      {"kind": "ui.navigation", "key": "create-done", "attrs": {"to": "/orders"}, "quote": "this.router.navigate(['/orders']);"},
      {"kind": "ui.message", "key": "ORDER.CREATE_FAILED", "attrs": {"key": "ORDER.CREATE_FAILED", "severity": "error"}, "quote": "error: () => this.toast.error('ORDER.CREATE_FAILED'),"}]},
  "ui/src/app/orders/order-create.component.html": {"purpose": "Template of the order creation form.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "create-title", "attrs": {"key": "ORDER.CREATE_TITLE", "role": "title"}, "quote": "<h2>{{ 'ORDER.CREATE_TITLE' | translate }}</h2>"},
      {"kind": "ui.action", "key": "submit", "attrs": {"handler": "submit", "label_key": "ORDER.CREATE", "form": "form"}, "quote": "(ngSubmit)=\"submit()\""},
      {"kind": "ui.field", "key": "customerName", "attrs": {"name": "customerName", "label_key": "ORDER.CUSTOMER_NAME", "control": "input"}, "quote": "<input formControlName=\"customerName\" />"},
      {"kind": "ui.field", "key": "quantity", "attrs": {"name": "quantity", "label_key": "ORDER.QUANTITY", "control": "number"}, "quote": "<input type=\"number\" formControlName=\"quantity\" />"},
      {"kind": "ui.navigation", "key": "create-back", "attrs": {"to": "/orders"}, "quote": "<a routerLink=\"/orders\">"}]},
  "ui/src/app/orders/order-detail.component.ts": {"purpose": "Order detail screen with approval.", "key_symbols": [{"name": "approve", "role": "approves the order"}],
    "functions": [
      {"q": "OrderDetailComponent.approve", "from": "approve(): void {", "len": 9, "calls": [["OrderApiService.approve", "this.orderApi.approve"], ["ToastService.success", "this.toast.success"], ["Router.navigate", "this.router.navigate"], ["ToastService.error", "this.toast.error"]]}],
    "facts": [
      {"kind": "ui.screen", "key": "OrderDetailComponent", "attrs": {"template": "./order-detail.component.html", "title_key": "ORDER.DETAIL_TITLE"}, "quote": "templateUrl: './order-detail.component.html',"},
      {"kind": "ui.message", "key": "ORDER.APPROVED_OK", "attrs": {"key": "ORDER.APPROVED_OK", "severity": "success"}, "quote": "this.toast.success('ORDER.APPROVED_OK');"},
      {"kind": "ui.navigation", "key": "detail-done", "attrs": {"to": "/orders"}, "quote": "this.router.navigate(['/orders']);"},
      {"kind": "ui.message", "key": "ORDER.APPROVE_FAILED", "attrs": {"key": "ORDER.APPROVE_FAILED", "severity": "error"}, "quote": "error: () => this.toast.error('ORDER.APPROVE_FAILED'),"}]},
  "ui/src/app/orders/order-detail.component.html": {"purpose": "Template of the order detail screen.", "functions": [],
    "facts": [
      {"kind": "ui.text", "key": "detail-title", "attrs": {"key": "ORDER.DETAIL_TITLE", "role": "title"}, "quote": "<h2>{{ 'ORDER.DETAIL_TITLE' | translate }}</h2>"},
      {"kind": "ui.action", "key": "approve", "attrs": {"handler": "approve", "label_key": "ORDER.APPROVE"}, "quote": "(click)=\"approve()\""},
      {"kind": "auth.permission", "key": "ui:MANAGER:approve", "attrs": {"subject": "MANAGER", "object": "approve", "source": "template", "layer": "ui"}, "quote": "*ngIf=\"auth.hasRole('MANAGER')\""},
      {"kind": "ui.navigation", "key": "detail-back", "attrs": {"to": "/orders"}, "quote": "<a routerLink=\"/orders\">"}]},
  "ui/src/app/orders/order-api.service.ts": {"purpose": "HTTP client for the order API.", "key_symbols": [{"name": "approve", "role": "calls the approve endpoint"}],
    "functions": [
      {"q": "OrderApiService.list", "from": "list(keyword: string)", "len": 3, "calls": []},
      {"q": "OrderApiService.create", "from": "create(body: unknown)", "len": 3, "calls": []},
      {"q": "OrderApiService.approve", "from": "approve(id: number)", "len": 3, "calls": []}],
    "facts": [
      {"kind": "contract.http.consumes", "key": "GET /api/orders?keyword=${keyword}", "attrs": {"method": "GET", "path": "/api/orders?keyword=${keyword}"}, "quote": "this.http.get<OrderView[]>(`/api/orders?keyword=${keyword}`);"},
      {"kind": "contract.http.consumes", "key": "POST /api/orders", "attrs": {"method": "POST", "path": "/api/orders"}, "quote": "this.http.post<OrderView>('/api/orders', body);"},
      {"kind": "contract.http.consumes", "key": "POST /api/orders/${id}/approve", "attrs": {"method": "POST", "path": "/api/orders/${id}/approve"}, "quote": "this.http.post<void>(`/api/orders/${id}/approve`, {});"}]},
  "backend/src/main/java/com/acme/order/security/Roles.java": {"purpose": "Role name constants.", "functions": [],
    "facts": [
      {"kind": "auth.role", "key": "SALES", "attrs": {"source": "constant"}, "quote": "public static final String SALES = \"SALES\";"},
      {"kind": "auth.role", "key": "MANAGER", "attrs": {"source": "constant"}, "quote": "public static final String MANAGER = \"MANAGER\";"}]},
  "backend/src/main/java/com/acme/order/domain/OrderStatus.java": {"purpose": "Order states.", "functions": [],
    "facts": [{"kind": "data.enum", "key": "OrderStatus", "attrs": {"values": ["PENDING", "APPROVED", "CANCELLED"]}, "quote": "public enum OrderStatus {", "len": 8}]},
  "backend/src/main/java/com/acme/order/domain/Order.java": {"purpose": "Order entity.", "key_symbols": [{"name": "setTotal", "role": "sets the total"}],
    "functions": [
      {"q": "Order.Order", "from": "public Order(String customerName, int quantity) {", "len": 4, "calls": []},
      {"q": "Order.getId", "from": "public Long getId()", "len": 1, "calls": []},
      {"q": "Order.getQuantity", "from": "public int getQuantity()", "len": 1, "calls": []},
      {"q": "Order.getStatus", "from": "public OrderStatus getStatus()", "len": 1, "calls": []},
      {"q": "Order.setTotal", "from": "public void setTotal(long total) {", "len": 3, "calls": []}],
    "facts": [
      {"kind": "data.entity", "key": "Order", "attrs": {"table": "orders", "fields": [{"name": "id", "type": "Long"}, {"name": "customerName", "type": "String"}, {"name": "quantity", "type": "int"}, {"name": "total", "type": "long"}, {"name": "status", "type": "OrderStatus", "default": "PENDING"}], "relations": []}, "quote": "@Table(name = \"orders\")", "len": 32}]},
  "backend/src/main/java/com/acme/order/domain/OrderRepository.java": {"purpose": "Order persistence.", "key_symbols": [{"name": "markApproved", "role": "approves in the database"}],
    "functions": [{"q": "OrderRepository.markApproved", "from": "@Modifying", "len": 3, "calls": []}],
    "facts": [
      {"kind": "data.effect", "key": "Order.update.markApproved", "attrs": {"entity": "Order", "op": "update", "via": "OrderRepository.markApproved"}, "quote": "@Query(\"UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'\")"},
      {"kind": "rule.state_transition", "key": "Order.status:PENDING->APPROVED", "attrs": {"entity": "Order", "field": "status", "from": ["PENDING"], "to": "APPROVED"}, "quote": "@Query(\"UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'\")"}]},
  "backend/src/main/java/com/acme/order/service/OrderService.java": {"purpose": "Order business logic.", "key_symbols": [{"name": "approve", "role": "approves an order"}, {"name": "create", "role": "creates an order"}],
    "functions": [
      {"q": "OrderService.create", "from": "public Order create(CreateOrderRequest request) {", "len": 5, "calls": [["Order", "new Order("], ["order.setTotal", "order.setTotal("], ["OrderRepository.save", "orderRepository.save("]]},
      {"q": "OrderService.approve", "from": "public void approve(Long id) {", "len": 11, "calls": [["OrderRepository.findById", "orderRepository.findById("], ["order.getStatus", "order.getStatus()"], ["StockService.hasStock", "stockService.hasStock("], ["order.getQuantity", "order.getQuantity()"], ["OrderRepository.markApproved", "orderRepository.markApproved("], ["NotificationService.notifyApproved", "notificationService.notifyApproved("]]},
      {"q": "OrderService.list", "from": "public List<Order> list(String keyword) {", "len": 3, "calls": [["OrderRepository.findAll", "orderRepository.findAll("]]}],
    "facts": [
      {"kind": "rule.calculation", "key": "Order.total", "attrs": {"target": "Order.total", "expression_text": "request.getQuantity() * UNIT_PRICE"}, "quote": "order.setTotal(request.getQuantity() * UNIT_PRICE);"},
      {"kind": "data.effect", "key": "Order.create.save", "attrs": {"entity": "Order", "op": "create", "via": "OrderRepository.save"}, "quote": "return orderRepository.save(order);"},
      {"kind": "data.effect", "key": "Order.read.findById", "attrs": {"entity": "Order", "op": "read", "via": "OrderRepository.findById"}, "quote": "Order order = orderRepository.findById(id).orElseThrow();"},
      {"kind": "rule.guard", "key": "OrderService.approve:status", "attrs": {"condition_text": "order.getStatus() != OrderStatus.PENDING", "negated": false, "outcome": "throw", "message": "Only pending orders can be approved", "exception_type": "IllegalStateException", "subjects": ["Order.status"]}, "quote": "if (order.getStatus() != OrderStatus.PENDING) {", "len": 3},
      {"kind": "rule.guard", "key": "OrderService.approve:stock", "attrs": {"condition_text": "!stockService.hasStock(order.getQuantity())", "negated": true, "outcome": "throw", "message": "Insufficient stock for this order", "exception_type": "IllegalStateException", "subjects": ["stock"]}, "quote": "if (!stockService.hasStock(order.getQuantity())) {", "len": 3},
      {"kind": "data.effect", "key": "Order.read.findAll", "attrs": {"entity": "Order", "op": "read", "via": "OrderRepository.findAll"}, "quote": "return orderRepository.findAll();"}]},
  "backend/src/main/java/com/acme/order/service/StockService.java": {"purpose": "In-memory stock check.", "key_symbols": [{"name": "hasStock", "role": "checks stock"}],
    "functions": [{"q": "StockService.hasStock", "from": "public boolean hasStock(int quantity) {", "len": 3, "calls": []}], "facts": []},
  "backend/src/main/java/com/acme/order/service/NotificationService.java": {"purpose": "Sends order e-mails.", "key_symbols": [{"name": "notifyApproved", "role": "mails the approval"}],
    "functions": [{"q": "NotificationService.notifyApproved", "from": "public void notifyApproved(Order order) {", "len": 5, "calls": []}],
    "facts": [{"kind": "notify.send", "key": "order-approved", "attrs": {"channel": "email", "template": "Order approved"}, "quote": "mailSender.send(message);"}]},
  "backend/src/main/java/com/acme/order/api/CreateOrderRequest.java": {"purpose": "Create order request body.",
    "functions": [
      {"q": "CreateOrderRequest.getCustomerName", "from": "public String getCustomerName()", "len": 1, "calls": []},
      {"q": "CreateOrderRequest.getQuantity", "from": "public int getQuantity()", "len": 1, "calls": []}],
    "facts": [
      {"kind": "rule.validation", "key": "api:customerName.required", "attrs": {"target": "customerName", "constraint": "required", "message": "Customer name is required", "layer": "api"}, "quote": "@NotBlank(message = \"Customer name is required\")"},
      {"kind": "rule.validation", "key": "api:quantity.min", "attrs": {"target": "quantity", "constraint": "min", "value": 1, "message": "Quantity must be at least 1", "layer": "api"}, "quote": "@Min(value = 1, message = \"Quantity must be at least 1\")"},
      {"kind": "rule.validation", "key": "api:quantity.max", "attrs": {"target": "quantity", "constraint": "max", "value": 100, "message": "Quantity must be at most 100", "layer": "api"}, "quote": "@Max(value = 100, message = \"Quantity must be at most 100\")"}]},
  "backend/src/main/java/com/acme/order/api/OrderController.java": {"purpose": "REST endpoints for orders.", "key_symbols": [{"name": "approve", "role": "approve endpoint"}],
    "functions": [
      {"q": "OrderController.list", "from": "public List<Order> list(", "len": 3, "calls": [["OrderService.list", "orderService.list("]]},
      {"q": "OrderController.create", "from": "public Order create(", "len": 3, "calls": [["OrderService.create", "orderService.create("]]},
      {"q": "OrderController.approve", "from": "public void approve(@PathVariable Long id) {", "len": 3, "calls": [["OrderService.approve", "orderService.approve("]]}],
    "facts": [
      {"kind": "auth.permission", "key": "api:SALES:OrderController.create", "attrs": {"subject": "SALES", "object": "OrderController.create", "source": "annotation", "layer": "api"}, "quote": "@PreAuthorize(\"hasRole('SALES')\")"},
      {"kind": "auth.permission", "key": "api:MANAGER:OrderController.approve", "attrs": {"subject": "MANAGER", "object": "OrderController.approve", "source": "annotation", "layer": "api"}, "quote": "@PreAuthorize(\"hasRole('MANAGER')\")"}]},
  "backend/src/main/resources/db/migration/V1__orders.sql": {"purpose": "Creates the orders table.", "functions": [],
    "facts": [
      {"kind": "data.table", "key": "orders", "attrs": {"comment": "Đơn hàng"}, "quote": "COMMENT ON TABLE orders IS 'Đơn hàng';"},
      {"kind": "data.column", "key": "orders.customer_name", "attrs": {"table": "orders", "type": "VARCHAR(30)", "nullable": false, "comment": "Tên khách hàng"}, "quote": "customer_name VARCHAR(30) NOT NULL,"},
      {"kind": "data.column", "key": "orders.status", "attrs": {"table": "orders", "type": "VARCHAR(20)", "nullable": true, "default": "PENDING"}, "quote": "status VARCHAR(20) DEFAULT 'PENDING'"},
      {"kind": "rule.validation", "key": "db:customer_name.required", "attrs": {"target": "orders.customer_name", "constraint": "required", "layer": "db"}, "quote": "customer_name VARCHAR(30) NOT NULL,"},
      {"kind": "rule.validation", "key": "db:customer_name.max_length", "attrs": {"target": "orders.customer_name", "constraint": "max_length", "value": 30, "layer": "db"}, "quote": "customer_name VARCHAR(30) NOT NULL,"}]}
}
```

Keep in mind: the `Order` entity fact's `len: 32` spans the class to its last line (37). The `@Query` line carries both the write effect and the transition, so they share a line (PC-20 puts `write` first).

- [ ] **Step 1: Write the failing tests**

```python
import pytest
from fixture_llm import fixture_understanding, GOLDEN, q
pytestmark = pytest.mark.asyncio

async def test_stage1_golden():
    u, snap, run = await fixture_understanding()
    assert sorted(u.components) == GOLDEN["components"]
    assert sorted(f.key for f in u.facts_of("contract.http.provides")) == GOLDEN["endpoints"]
    assert sorted([q(u, e.src), q(u, e.dst)] for e in u.edges if e.kind == "link") == GOLDEN["links"]
    assert [{"id": e.id, "write": e.write, "entities": e.entities} for e in u.entries] == GOLDEN["entries"]
    for qual, text in GOLDEN["labels_in_top3"]:                                  # AC-70
        assert text in [l.text for l in u.labels[u.fn_by_qualified(qual).id]], (qual, text)
    t = u.facts_of("test.case")[0]
    assert [q(u, x) for x in t.attrs["targets"]] == GOLDEN["test_targets"]["shouldRejectWhenStockEmpty"]
    b = u.brief
    assert [[a.name, a.kind] for a in b.actors] == GOLDEN["actors"]
    assert [{"id": c.id, "code": c.code, "primary_entity": c.primary_entity, "entries": sorted(c.entries)}
            for c in b.capabilities] == GOLDEN["capabilities"]
    assert [{"name": e.name, "states": e.states} for e in b.entities] == GOLDEN["entities"]
    assert [[x.name, x.kind] for x in b.external_systems] == GOLDEN["external_systems"]
    assert [[k.kind, k.subject] for k in b.unknowns] == GOLDEN["brief_unknowns"]
    assert u.stats["facts_dropped_ungrounded"] == 0 and u.stats["facts_dropped_short_quote"] == 0

async def test_stage1_top_thing_label():
    u, _, _ = await fixture_understanding()
    thing = [l for l in u.labels["data.entity:Order"] if l.cls == "thing"]
    assert thing[0].text == GOLDEN["top_thing_label"]["Order"]

async def test_stage1_without_readme():
    u, snap, _ = await fixture_understanding(readme=False)
    assert "README.md" not in snap and sorted(u.components) == GOLDEN["components"]

async def test_stage1_prompt_sizes():
    _, _, run = await fixture_understanding()
    assert run.meter.summary()["extract"]["max_in"] <= 8000                     # FA App. A: largest prompt ≤ 8K
```

- [ ] **Step 2: Run to verify failure.** `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_understand.py -v -p no:cacheprovider`
- [ ] **Step 3: Implement `understand.py`; write the extraction JSON and `fixture_llm.py`.** When a golden assertion fails, trace it to the owning module (Tasks 1–9) and fix that module. If the golden contradicts a rule of this plan, stop and report the assertion and the rule; never edit the golden silently.
- [ ] **Step 4: Run to verify pass.**
- [ ] **Step 5: Run the full new suite.**

---

# Stage 2 — Engine v2 (developer wiki)

