# Task 10 report: fixture app and golden file

Status: DONE

## Files created (line counts from wc -l)

Under deepwiki-open/tests/fixtures/order_app/:
- README.md: 12
- ui/src/app/app.routes.ts: 11
- ui/src/app/orders/order-list.component.ts: 21
- ui/src/app/orders/order-list.component.html: 11
- ui/src/app/orders/order-create.component.ts: 29
- ui/src/app/orders/order-create.component.html: 10
- ui/src/app/orders/order-detail.component.ts: 26
- ui/src/app/orders/order-detail.component.html: 10
- ui/src/app/orders/order-api.service.ts: 22
- ui/src/assets/i18n/vi.json: 19
- backend/src/main/java/com/acme/order/security/Roles.java: 12
- backend/src/main/java/com/acme/order/domain/OrderStatus.java: 10
- backend/src/main/java/com/acme/order/domain/Order.java: 37
- backend/src/main/java/com/acme/order/domain/OrderRepository.java: 12
- backend/src/main/java/com/acme/order/service/OrderService.java: 49
- backend/src/main/java/com/acme/order/service/StockService.java: 13
- backend/src/main/java/com/acme/order/service/NotificationService.java: 21
- backend/src/main/java/com/acme/order/api/CreateOrderRequest.java: 17
- backend/src/main/java/com/acme/order/api/OrderController.java: 35
- backend/src/main/resources/db/migration/V1__orders.sql: 10
- backend/src/test/java/com/acme/order/service/OrderServiceTest.java: 14

Plus:
- tests/fixtures/order_app.golden.json
- tests/backend/understanding/test_und_fixture.py

Total: 21 fixture files, 1 golden JSON, 1 test file.

## Checks

- Fixture file count: 21 (matches golden `"files": 21`).
- CR check: no carriage returns in tests/fixtures/order_app or the golden file (verified with a byte scan and grep).
- Golden JSON parses (json.load OK).
- Test: `tests/backend/understanding/test_und_fixture.py::test_fixture_files_and_golden_parse` PASSED.
- Full suite `tests/backend/understanding`: 8 passed.

## Test output tail

```
tests/backend/understanding/test_und_fixture.py::test_fixture_files_and_golden_parse PASSED [100%]
1 passed, 1 warning in 3.00s
```
Full suite: `8 passed, 1 warning in 3.63s`.

## Notes

- The first run failed at collection because `api/services/wiki/understanding/files.py` did not exist yet (Task 1 in progress). I waited in the background; the module appeared and the test passed on the first run after that. No changes were made in `api/services/wiki/understanding/`.
- No inconsistency found between the brief's fixture files and the golden file for the checks this test makes. The golden `components` and `"files": 21` agree with the fixture layout as far as the test exercises them. The deeper golden expectations (entries, links, rules, etc.) are for later tasks and were not checked here.
- Files were copied from the brief content with no reformatting. Vietnamese text is UTF-8.
