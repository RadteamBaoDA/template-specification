### Task 10: Fixture app (FA App. A test repo 1) and golden file

`difficulty: normal` — copy exact file contents.
Checks covered: data for AC-70, AC-74..80, H1, H2, G1–G4.

**Files:**
- Create: the 21 files below under `tests/fixtures/order_app/`, and `tests/fixtures/order_app.golden.json`
- Test: `tests/backend/understanding/test_und_fixture.py`

**Interfaces:**
- Produces: the fixture directory `tests/fixtures/order_app` (tests compute it as `Path(__file__).parents[2] / "fixtures" / "order_app"`) and the golden JSON below.

Write every file exactly as shown (UTF-8, LF, final newline). Do not reformat: Task 11 finds lines by anchor text.

`README.md`
```markdown
# Order App

Small order management app used as a test fixture.

## Modules

- ui: Angular screens for orders
- backend: Spring Boot API for orders

## Build

Run `mvn package` in backend and `npm run build` in ui.
```

`ui/src/app/app.routes.ts`
```ts
import { Routes } from '@angular/router';
import { OrderListComponent } from './orders/order-list.component';
import { OrderCreateComponent } from './orders/order-create.component';
import { OrderDetailComponent } from './orders/order-detail.component';

export const routes: Routes = [
  { path: '', redirectTo: 'orders', pathMatch: 'full' },
  { path: 'orders', component: OrderListComponent },
  { path: 'orders/new', component: OrderCreateComponent },
  { path: 'orders/:id', component: OrderDetailComponent },
];
```

`ui/src/app/orders/order-list.component.ts`
```ts
import { Component, OnInit } from '@angular/core';
import { OrderApiService, OrderView } from './order-api.service';

@Component({
  selector: 'app-order-list',
  templateUrl: './order-list.component.html',
})
export class OrderListComponent implements OnInit {
  orders: OrderView[] = [];
  keyword = '';

  constructor(private orderApi: OrderApiService) {}

  ngOnInit(): void {
    this.search();
  }

  search(): void {
    this.orderApi.list(this.keyword).subscribe(rows => (this.orders = rows));
  }
}
```

`ui/src/app/orders/order-list.component.html`
```html
<h2>{{ 'ORDER.LIST_TITLE' | translate }}</h2>
<p>{{ 'ORDER.CREATE_HINT' | translate }}</p>
<input [(ngModel)]="keyword" name="keyword" />
<button (click)="search()">{{ 'ORDER.SEARCH' | translate }}</button>
<a routerLink="/orders/new">{{ 'ORDER.NEW' | translate }}</a>
<table>
  <tr *ngFor="let o of orders">
    <td><a [routerLink]="['/orders', o.id]">{{ o.customerName }}</a></td>
    <td>{{ o.status }}</td>
  </tr>
</table>
```

`ui/src/app/orders/order-create.component.ts`
```ts
import { Component } from '@angular/core';
import { FormBuilder, Validators } from '@angular/forms';
import { Router } from '@angular/router';
import { OrderApiService } from './order-api.service';
import { ToastService } from '../toast.service';

@Component({
  selector: 'app-order-create',
  templateUrl: './order-create.component.html',
})
export class OrderCreateComponent {
  form = this.fb.group({
    customerName: ['', [Validators.required, Validators.maxLength(50)]],
    quantity: [1],
  });

  constructor(private fb: FormBuilder, private orderApi: OrderApiService,
              private toast: ToastService, private router: Router) {}

  submit(): void {
    this.orderApi.create(this.form.value).subscribe({
      next: () => {
        this.toast.success('ORDER.CREATED_OK');
        this.router.navigate(['/orders']);
      },
      error: () => this.toast.error('ORDER.CREATE_FAILED'),
    });
  }
}
```

`ui/src/app/orders/order-create.component.html`
```html
<h2>{{ 'ORDER.CREATE_TITLE' | translate }}</h2>
<form [formGroup]="form" (ngSubmit)="submit()">
  <label>{{ 'ORDER.CUSTOMER_NAME' | translate }}</label>
  <input formControlName="customerName" />
  <label>{{ 'ORDER.QUANTITY' | translate }}</label>
  <input type="number" formControlName="quantity" />
  <button type="submit">{{ 'ORDER.CREATE' | translate }}</button>
</form>
<a routerLink="/orders">{{ 'ORDER.BACK' | translate }}</a>
<p>{{ 'ORDER.CREATE_HINT' | translate }}</p>
```

`ui/src/app/orders/order-detail.component.ts`
```ts
import { Component } from '@angular/core';
import { Router } from '@angular/router';
import { OrderApiService, OrderView } from './order-api.service';
import { AuthService } from '../auth.service';
import { ToastService } from '../toast.service';

@Component({
  selector: 'app-order-detail',
  templateUrl: './order-detail.component.html',
})
export class OrderDetailComponent {
  order: OrderView = history.state.order;

  constructor(private router: Router, private orderApi: OrderApiService,
              public auth: AuthService, private toast: ToastService) {}

  approve(): void {
    this.orderApi.approve(this.order.id).subscribe({
      next: () => {
        this.toast.success('ORDER.APPROVED_OK');
        this.router.navigate(['/orders']);
      },
      error: () => this.toast.error('ORDER.APPROVE_FAILED'),
    });
  }
}
```

`ui/src/app/orders/order-detail.component.html`
```html
<h2>{{ 'ORDER.DETAIL_TITLE' | translate }}</h2>
<dl>
  <dt>{{ 'ORDER.CUSTOMER_NAME' | translate }}</dt>
  <dd>{{ order.customerName }}</dd>
  <dt>{{ 'ORDER.QUANTITY' | translate }}</dt>
  <dd>{{ order.quantity }}</dd>
</dl>
<button *ngIf="auth.hasRole('MANAGER')" (click)="approve()">{{ 'ORDER.APPROVE' | translate }}</button>
<a routerLink="/orders">{{ 'ORDER.BACK' | translate }}</a>
<p>{{ order.status }}</p>
```

`ui/src/app/orders/order-api.service.ts`
```ts
import { Injectable } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { Observable } from 'rxjs';

export interface OrderView { id: number; customerName: string; quantity: number; status: string; }

@Injectable({ providedIn: 'root' })
export class OrderApiService {
  constructor(private http: HttpClient) {}

  list(keyword: string): Observable<OrderView[]> {
    return this.http.get<OrderView[]>(`/api/orders?keyword=${keyword}`);
  }

  create(body: unknown): Observable<OrderView> {
    return this.http.post<OrderView>('/api/orders', body);
  }

  approve(id: number): Observable<void> {
    return this.http.post<void>(`/api/orders/${id}/approve`, {});
  }
}
```

`ui/src/assets/i18n/vi.json`
```json
{
  "ORDER": {
    "LIST_TITLE": "Danh sách đơn hàng",
    "CREATE_TITLE": "Tạo đơn hàng",
    "DETAIL_TITLE": "Chi tiết đơn hàng",
    "CREATE_HINT": "Nhập thông tin đơn hàng",
    "SEARCH": "Tìm kiếm",
    "NEW": "Đơn mới",
    "CREATE": "Tạo đơn",
    "APPROVE": "Duyệt đơn",
    "BACK": "Quay lại",
    "CUSTOMER_NAME": "Tên khách hàng",
    "QUANTITY": "Số lượng",
    "CREATED_OK": "Đã tạo đơn hàng",
    "APPROVED_OK": "Đã duyệt đơn hàng",
    "CREATE_FAILED": "Không tạo được đơn hàng",
    "APPROVE_FAILED": "Không duyệt được đơn hàng"
  }
}
```

`backend/src/main/java/com/acme/order/security/Roles.java`
```java
package com.acme.order.security;

/**
 * Role names used in @PreAuthorize expressions.
 */
public final class Roles {
    public static final String SALES = "SALES";
    public static final String MANAGER = "MANAGER";

    private Roles() {
    }
}
```

`backend/src/main/java/com/acme/order/domain/OrderStatus.java`
```java
package com.acme.order.domain;

public enum OrderStatus {
    /** Waiting for a manager. */
    PENDING,
    /** Approved by a manager. */
    APPROVED,
    /** Cancelled before approval. */
    CANCELLED
}
```

`backend/src/main/java/com/acme/order/domain/Order.java`
```java
package com.acme.order.domain;

import jakarta.persistence.*;

@Entity
@Table(name = "orders")
public class Order {
    @Id
    @GeneratedValue
    private Long id;

    @Column(name = "customer_name")
    private String customerName;

    private int quantity;

    private long total;

    @Enumerated(EnumType.STRING)
    private OrderStatus status = OrderStatus.PENDING;

    protected Order() {
    }

    public Order(String customerName, int quantity) {
        this.customerName = customerName;
        this.quantity = quantity;
    }

    public Long getId() { return id; }
    public int getQuantity() { return quantity; }
    public OrderStatus getStatus() { return status; }

    public void setTotal(long total) {
        this.total = total;
    }
}
```

`backend/src/main/java/com/acme/order/domain/OrderRepository.java`
```java
package com.acme.order.domain;

import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Modifying;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.repository.query.Param;

public interface OrderRepository extends JpaRepository<Order, Long> {
    @Modifying
    @Query("UPDATE Order o SET o.status = 'APPROVED' WHERE o.id = :id AND o.status = 'PENDING'")
    int markApproved(@Param("id") Long id);
}
```

`backend/src/main/java/com/acme/order/service/OrderService.java`
```java
package com.acme.order.service;

import com.acme.order.api.CreateOrderRequest;
import com.acme.order.domain.Order;
import com.acme.order.domain.OrderRepository;
import com.acme.order.domain.OrderStatus;
import java.util.List;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class OrderService {
    private static final long UNIT_PRICE = 1000;

    private final OrderRepository orderRepository;
    private final StockService stockService;
    private final NotificationService notificationService;

    public OrderService(OrderRepository orderRepository, StockService stockService,
                        NotificationService notificationService) {
        this.orderRepository = orderRepository;
        this.stockService = stockService;
        this.notificationService = notificationService;
    }

    @Transactional
    public Order create(CreateOrderRequest request) {
        Order order = new Order(request.getCustomerName(), request.getQuantity());
        order.setTotal(request.getQuantity() * UNIT_PRICE);
        return orderRepository.save(order);
    }

    @Transactional
    public void approve(Long id) {
        Order order = orderRepository.findById(id).orElseThrow();
        if (order.getStatus() != OrderStatus.PENDING) {
            throw new IllegalStateException("Only pending orders can be approved");
        }
        if (!stockService.hasStock(order.getQuantity())) {
            throw new IllegalStateException("Insufficient stock for this order");
        }
        orderRepository.markApproved(id);
        notificationService.notifyApproved(order);
    }

    public List<Order> list(String keyword) {
        return orderRepository.findAll();
    }
}
```

`backend/src/main/java/com/acme/order/service/StockService.java`
```java
package com.acme.order.service;

import java.util.concurrent.atomic.AtomicInteger;
import org.springframework.stereotype.Service;

@Service
public class StockService {
    private final AtomicInteger available = new AtomicInteger(100);

    public boolean hasStock(int quantity) {
        return available.get() >= quantity;
    }
}
```

`backend/src/main/java/com/acme/order/service/NotificationService.java`
```java
package com.acme.order.service;

import com.acme.order.domain.Order;
import org.springframework.mail.SimpleMailMessage;
import org.springframework.mail.javamail.JavaMailSender;
import org.springframework.stereotype.Service;

@Service
public class NotificationService {
    private final JavaMailSender mailSender;

    public NotificationService(JavaMailSender mailSender) {
        this.mailSender = mailSender;
    }

    public void notifyApproved(Order order) {
        SimpleMailMessage message = new SimpleMailMessage();
        message.setSubject("Order " + order.getId() + " approved");
        mailSender.send(message);
    }
}
```

`backend/src/main/java/com/acme/order/api/CreateOrderRequest.java`
```java
package com.acme.order.api;

import jakarta.validation.constraints.Max;
import jakarta.validation.constraints.Min;
import jakarta.validation.constraints.NotBlank;

public class CreateOrderRequest {
    @NotBlank(message = "Customer name is required")
    private String customerName;

    @Min(value = 1, message = "Quantity must be at least 1")
    @Max(value = 100, message = "Quantity must be at most 100")
    private int quantity;

    public String getCustomerName() { return customerName; }
    public int getQuantity() { return quantity; }
}
```

`backend/src/main/java/com/acme/order/api/OrderController.java`
```java
package com.acme.order.api;

import com.acme.order.domain.Order;
import com.acme.order.service.OrderService;
import jakarta.validation.Valid;
import java.util.List;
import org.springframework.security.access.prepost.PreAuthorize;
import org.springframework.web.bind.annotation.*;

@RestController
@RequestMapping("/api/orders")
public class OrderController {
    private final OrderService orderService;

    public OrderController(OrderService orderService) {
        this.orderService = orderService;
    }

    @GetMapping
    public List<Order> list(@RequestParam(defaultValue = "") String keyword) {
        return orderService.list(keyword);
    }

    @PostMapping
    @PreAuthorize("hasRole('SALES')")
    public Order create(@Valid @RequestBody CreateOrderRequest request) {
        return orderService.create(request);
    }

    @PostMapping("/{id}/approve")
    @PreAuthorize("hasRole('MANAGER')")
    public void approve(@PathVariable Long id) {
        orderService.approve(id);
    }
}
```

`backend/src/main/resources/db/migration/V1__orders.sql`
```sql
CREATE TABLE orders (
    id BIGINT PRIMARY KEY,
    customer_name VARCHAR(30) NOT NULL,
    quantity INT,
    total BIGINT,
    status VARCHAR(20) DEFAULT 'PENDING'
);

COMMENT ON TABLE orders IS 'Đơn hàng';
COMMENT ON COLUMN orders.customer_name IS 'Tên khách hàng';
```

`backend/src/test/java/com/acme/order/service/OrderServiceTest.java`
```java
package com.acme.order.service;

import static org.junit.jupiter.api.Assertions.assertThrows;

import org.junit.jupiter.api.Test;

class OrderServiceTest {
    private final OrderService orderService = TestOrders.serviceWithEmptyStock();

    @Test
    void shouldRejectWhenStockEmpty() {
        assertThrows(IllegalStateException.class, () -> orderService.approve(1L));
    }
}
```

`tests/fixtures/order_app.golden.json` (exact content):
```json
{
  "files": 21,
  "components": ["backend/api", "backend/db/migration", "backend/domain", "backend/security", "backend/service", "ui/app", "ui/app/orders", "ui/assets/i18n"],
  "endpoints": ["GET /api/orders", "POST /api/orders", "POST /api/orders/{id}/approve"],
  "links": [["OrderApiService.approve", "OrderController.approve"], ["OrderApiService.create", "OrderController.create"], ["OrderApiService.list", "OrderController.list"]],
  "entries": [
    {"id": "ui_action:OrderCreateComponent#submit", "write": true, "entities": {"Order": 2}},
    {"id": "ui_action:OrderDetailComponent#approve", "write": true, "entities": {"Order": 2}},
    {"id": "ui_action:OrderListComponent#search", "write": false, "entities": {"Order": 1}}
  ],
  "labels_in_top3": [["OrderController.approve", "Duyệt đơn"], ["OrderService.approve", "Duyệt đơn"], ["OrderService.approve", "should reject when stock empty"]],
  "top_thing_label": {"Order": "Đơn hàng"},
  "test_targets": {"shouldRejectWhenStockEmpty": ["OrderService.approve"]},
  "actors": [["MANAGER", "human"], ["SALES", "human"]],
  "capabilities": [{"id": "cap-3b0443a9", "code": "ORD", "primary_entity": "Order",
    "entries": ["ui_action:OrderCreateComponent#submit", "ui_action:OrderDetailComponent#approve", "ui_action:OrderListComponent#search"]}],
  "entities": [{"name": "Order", "states": ["APPROVED", "CANCELLED", "PENDING"]}],
  "external_systems": [["email", "mail"]],
  "brief_unknowns": [["state_gap", "Order.status:CANCELLED"]],
  "rules": [
    {"id": "BR-ORD-01", "class": "validation", "source": "validation", "target": "customername", "constraint": "max_length", "enforced_at": ["db", "ui"], "values": {"db": 30, "ui": 50}, "inconsistency": true},
    {"id": "BR-ORD-02", "class": "validation", "source": "validation", "target": "customername", "constraint": "required", "enforced_at": ["api", "db", "ui"], "message": "Customer name is required", "inconsistency": false},
    {"id": "BR-ORD-03", "class": "validation", "source": "validation", "target": "quantity", "constraint": "max", "enforced_at": ["api"], "values": {"api": 100}, "message": "Quantity must be at most 100", "inconsistency": false},
    {"id": "BR-ORD-04", "class": "validation", "source": "validation", "target": "quantity", "constraint": "min", "enforced_at": ["api"], "values": {"api": 1}, "message": "Quantity must be at least 1", "inconsistency": false},
    {"id": "BR-ORD-05", "class": "validation", "source": "guard", "message": "Insufficient stock for this order"},
    {"id": "BR-ORD-06", "class": "state", "source": "guard", "message": "Only pending orders can be approved"},
    {"id": "BR-ORD-07", "class": "state", "source": "transition", "entity": "Order", "field": "status", "from": ["PENDING"], "to": "APPROVED"},
    {"id": "BR-ORD-08", "class": "calculation", "source": "calculation", "target": "Order.total"}
  ],
  "use_cases": [
    {"id": "UC-ORD-01", "kind": "command", "handler": "OrderCreateComponent.submit", "actors": ["SALES"], "inputs": ["customerName", "quantity"],
     "preconditions": [{"kind": "permission", "roles": ["SALES"]}, {"kind": "navigation", "path": ["OrderListComponent", "OrderCreateComponent"]}],
     "steps": [
       {"type": "actor_action", "screen": "OrderCreateComponent", "label": "Tạo đơn"},
       {"type": "validate_input", "rules": ["BR-ORD-01", "BR-ORD-02", "BR-ORD-03", "BR-ORD-04"]},
       {"type": "calculate", "target": "Order.total", "rule": "BR-ORD-08"},
       {"type": "write", "entity": "Order", "op": "create"},
       {"type": "result", "screen": "OrderListComponent", "message": "Đã tạo đơn hàng"}],
     "exceptions": [
       {"kind": "validation", "field": "customername", "outcome": "Customer name is required", "no_data_change": true},
       {"kind": "validation", "field": "quantity", "outcome": "Quantity must be at most 100; Quantity must be at least 1", "no_data_change": true},
       {"kind": "permission", "outcome": "denied", "no_data_change": true},
       {"kind": "error_handler", "outcome": "Không tạo được đơn hàng", "no_data_change": false}],
     "postconditions": [{"kind": "write", "entity": "Order", "op": "create"}]},
    {"id": "UC-ORD-02", "kind": "command", "handler": "OrderDetailComponent.approve", "actors": ["MANAGER"], "inputs": [],
     "preconditions": [{"kind": "permission", "roles": ["MANAGER"]}, {"kind": "navigation", "path": ["OrderListComponent", "OrderDetailComponent"]}, {"kind": "state", "entity": "Order", "field": "status", "values": ["PENDING"]}],
     "steps": [
       {"type": "actor_action", "screen": "OrderDetailComponent", "label": "Duyệt đơn"},
       {"type": "check", "rule": "BR-ORD-05"},
       {"type": "write", "entity": "Order", "op": "update"},
       {"type": "transition", "entity": "Order", "from": ["PENDING"], "to": "APPROVED"},
       {"type": "notify", "channel": "email"},
       {"type": "result", "screen": "OrderListComponent", "message": "Đã duyệt đơn hàng"}],
     "exceptions": [
       {"kind": "guard", "rule": "BR-ORD-06", "outcome": "Only pending orders can be approved", "no_data_change": true},
       {"kind": "guard", "rule": "BR-ORD-05", "outcome": "Insufficient stock for this order", "no_data_change": true},
       {"kind": "permission", "outcome": "denied", "no_data_change": true},
       {"kind": "error_handler", "outcome": "Không duyệt được đơn hàng", "no_data_change": false}],
     "postconditions": [{"kind": "write", "entity": "Order", "op": "update"}, {"kind": "transition", "entity": "Order", "from": ["PENDING"], "to": "APPROVED"}, {"kind": "notify", "channel": "email"}]},
    {"id": "UC-ORD-03", "kind": "query", "screen": "OrderListComponent", "entity": "Order", "actors": ["User (not determined)"], "entries": ["ui_action:OrderListComponent#search"]}
  ],
  "state_machines": [{"entity": "Order", "field": "status", "states": ["APPROVED", "CANCELLED", "PENDING"], "initial": "PENDING",
    "transitions": [{"from": "PENDING", "to": "APPROVED", "use_cases": ["UC-ORD-02"]}], "final": ["APPROVED", "CANCELLED"], "no_incoming": ["CANCELLED"]}],
  "permission_matrix": {"roles": ["MANAGER", "SALES"], "allowed": [["MANAGER", "UC-ORD-02"], ["SALES", "UC-ORD-01"]], "ui_only": []},
  "scenario_counts": {"UC-ORD-01": 7, "UC-ORD-02": 7, "UC-ORD-03": 1},
  "boundaries": {"UC-ORD-01": {"customername": [[30, "accepted"], [31, "rejected"]], "quantity": [[0, "rejected"], [1, "accepted"], [100, "accepted"], [101, "rejected"]]}},
  "covered": [["TS-UC-ORD-02-03", "shouldRejectWhenStockEmpty"]],
  "functional_unknowns": [["rule_inconsistency", "customername:max_length"]],
  "frame": {"concise_budget": 8, "concise_component_pages": 4, "comprehensive_budget": 16, "comprehensive_component_pages": 8}
}
```

- [ ] **Step 1: Write the failing test**

```python
import json
from pathlib import Path
from api.services.wiki.understanding.files import read_repo_files

ROOT = Path(__file__).parents[2] / "fixtures"

def test_fixture_files_and_golden_parse():
    snap = read_repo_files(str(ROOT / "order_app"))
    golden = json.loads((ROOT / "order_app.golden.json").read_text(encoding="utf-8"))
    assert len(snap) == golden["files"] == 21
    assert all(not f.skipped for f in snap.values())
    assert all(len(f.lines) >= 10 for f in snap.values() if f.kind == "code" and not f.is_test)
    comps = sorted({f.component for f in snap.values() if f.kind in ("code", "config", "i18n") and not f.is_test})
    assert comps == golden["components"]
    assert "Duyệt đơn" in snap["ui/src/assets/i18n/vi.json"].text
```

- [ ] **Step 2: Run it** — `.venv/Scripts/python -m pytest tests/backend/understanding/test_und_fixture.py -v -p no:cacheprovider`. Expected: FAIL (files missing).
- [ ] **Step 3: Create the files** exactly as above.
- [ ] **Step 4: Run it again.** Expected: PASS. If the file count differs, check what `read_repo_files` drops (exclusions in `api/config/repo.json`; never edit that file) and report it instead of changing the fixture.
- [ ] **Step 5: Run the full new suite.**

---

