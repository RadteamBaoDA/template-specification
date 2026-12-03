# SRS — Thu thập mức sử dụng token và Dashboard theo từng người dùng

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-TOKDASH-001 |
| Phiên bản | 1.0 (bản nháp) |
| Ngày | 2026-12-03 |
| Đối tượng đọc | Agent triển khai và kỹ sư |
| Ngôn ngữ | Tiếng Việt (bản tiếng Anh `2026-12-03-token-dashboard-design.en.md` là bản chuẩn khi có khác biệt) |
| Trạng thái | Đã ghi nhận quyết định của chủ dự án (§13) |

---

## 0. Quy ước

- Các từ khóa **MUST**, **MUST NOT**, **SHOULD**, **MAY** theo RFC 2119.
- Mã yêu cầu: `FR-CAP-nn` thu thập (capture), `FR-BUF-nn` buffer và flush, `FR-DB-nn` lưu trữ, `FR-COST-nn` chi phí, `FR-API-nn` API đọc, `UI-nn` giao diện người dùng, `NFR-nn` phi chức năng, `AC-nn` kiểm thử nghiệm thu.
- Mọi thứ trong tài liệu này được xây dựng bên trong **ứng dụng RAG hiện có** (Node.js, PostgreSQL, Redis). Không thêm service mới.
- "LLM call" = một lệnh gọi model qua OpenAI SDK client dùng chung của ứng dụng (chat completion, embedding, rerank, hoặc bất kỳ lệnh gọi model nào khác).
- "RAG request" = một đơn vị công việc do người dùng kích hoạt (một câu hỏi chat, một job ingestion tài liệu) và có thể thực hiện nhiều LLM call.
- Mọi giá trị mặc định đều là setting có thể cấu hình, trừ khi được đánh dấu *(fixed)*.
- `[ref: X]` trỏ tới một bản triển khai tham chiếu trong repo này. Dùng để hiểu hành vi; không sao chép code.
- Các mục đánh dấu **(người viết spec tự quyết)** do người viết spec quyết định, không phải chủ dự án. Chủ dự án có thể bác bỏ.

---

## 1. Mục đích và phạm vi

### 1.1 Lý do
Chủ dự án muốn xem mỗi người dùng và toàn hệ thống tiêu thụ bao nhiêu token, theo ngày, tháng và năm, nhằm:
1. báo cáo mức sử dụng,
2. biết ai dùng hệ thống nhiều và ai dùng ít,
3. theo dõi chi phí model.

Các con số phục vụ báo cáo và giám sát. Chúng **không** dùng để tính tiền hay chặn request. Điều này cho phép thiết kế ưu tiên tốc độ của request path hơn là độ bền dữ liệu tuyệt đối.

### 1.2 Mục tiêu
- G1. Ghi lại mức sử dụng token cho mọi LLM call, gắn với một người dùng và một RAG request.
- G2. Việc ghi nhận không làm tăng độ trễ đo được của chat, retrieval hay ingestion, ở mức concurrency cao.
- G3. Một dashboard nơi mỗi người dùng xem mức sử dụng của chính mình, còn admin xem mức sử dụng toàn hệ thống và bảng xếp hạng theo người dùng.

### 1.3 Ngoài phạm vi (v1)
- Ngân sách, quota, rate limit, cảnh báo, hoặc chặn người dùng dựa trên mức sử dụng.
- Xuất hóa đơn hoặc kế toán chia chi phí (chargeback) ở mức chính xác.
- Giao diện duyệt từng usage event thô.
- Giao diện chỉnh sửa giá model.
- Phân tích theo từng nhóm (team) hoặc từng knowledge base.

### 1.4 Yêu cầu cấm (MUST NOT xảy ra)
- AR-1. Lỗi khi ghi nhận usage (buffer đầy, database ngừng hoạt động, bug trong recorder) **MUST NOT** làm LLM call thất bại, bị trễ hoặc thay đổi kết quả.
- AR-2. Request path **MUST NOT** thực hiện I/O database hoặc mạng để ghi nhận usage.
- AR-3. Nội dung prompt, nội dung completion, nội dung tài liệu và embedding **MUST NOT** được lưu trong bất kỳ bảng usage nào.
- AR-4. Người dùng không phải admin **MUST NOT** đọc được mức sử dụng của người dùng khác qua bất kỳ endpoint nào.
- AR-5. Việc flush usage **MUST NOT** lấy connection từ pool PostgreSQL chính của ứng dụng.

### 1.5 Định cỡ
"Hiện tại" là số liệu của chủ dự án. "Trần thiết kế" là mức thiết kế được định cỡ **(người viết spec tự quyết)**, để hệ thống lớn lên mà không phải thiết kế lại.

| Đại lượng | Hiện tại (chủ dự án) | Trần thiết kế |
|---|---|---|
| Số pod backend | 1 | 2 đến 20 |
| Request đỉnh | khoảng 200 mỗi giây | 500 mỗi giây |
| LLM call mỗi RAG request | chưa nêu; giả định 4 | trung bình 4 |
| Usage event đỉnh | khoảng 800 mỗi giây | 2.000 mỗi giây, trên tất cả pod |
| Người dùng đã đăng ký | chưa nêu | 5.000 đến 50.000 |

Con số 200 request mỗi giây của chủ dự án được coi là RAG request, tức trường hợp xấu nhất. Ở tải hiện tại, một lần flush mang khoảng 4.000 event mỗi 5 s, dưới ngưỡng 5.000, nên flush chạy theo timer. Với một pod thì không có tranh chấp lock giữa các pod; việc sắp xếp khóa ở FR-DB-31 vẫn bắt buộc để thêm pod thứ hai không cần sửa gì.

Nếu số liệu thực tế cao hơn khoảng 5 lần, hoặc có hơn vài chục pod, hãy chuyển sink sang phương án B ở §2.

---

## 2. Các phương án đã xem xét

Cả ba phương án đều dùng chung điểm thu thập (shared LLM client) và nơi lưu trữ (PostgreSQL). Chúng khác nhau ở cách event đi từ ứng dụng tới database.

| | A. Buffer trong process, mỗi pod ghi vào PostgreSQL | B. Redis Stream và một writer worker | C. LiteLLM proxy làm gateway |
|---|---|---|---|
| Cách làm | Client wrapper đẩy vào một buffer trong bộ nhớ có giới hạn. Mỗi pod ghi batch sau mỗi vài giây qua một pool nhỏ riêng. | Wrapper gửi `XADD` mà không await. Một worker đọc stream trong consumer group và ghi batch. | Ứng dụng trỏ base URL tới một LiteLLM proxy, proxy tự ghi nhận chi phí. |
| Chi phí trên request path | Một lệnh push vào mảng | Một lệnh Redis không await | Thêm một network hop cho mỗi LLM call |
| Dữ liệu mất khi pod chết | Tối đa một flush interval | Gần như không mất | Giống LiteLLM |
| Thành phần mới | Không | Một worker process, giám sát stream | Cả một service cùng database của nó |
| Tranh chấp database | Nhiều pod upsert cùng các dòng; xử lý bằng thứ tự key và retry | Một writer duy nhất, không có | Không áp dụng |

**Chọn: A** (quyết định của chủ dự án). Mục đích là báo cáo, nên mất vài giây dữ liệu khi pod crash là chấp nhận được, và A không thêm gì cần vận hành.

**Loại C:** thêm hạ tầng và độ trễ, dashboard theo từng người dùng vẫn phải xây trong ứng dụng RAG, và việc gom nhiều call thành một RAG request khó hơn khi làm từ bên ngoài ứng dụng.

**Đường nâng cấp lên B:** §5 định nghĩa buffer và flusher sau một ranh giới nội bộ `flush(batch)` duy nhất. Chuyển sang B nghĩa là thay đổi việc `flush` làm (gửi sang Redis thay vì PostgreSQL) và chuyển phần SQL vào một worker. Chưa xây phần này bây giờ.

**Những gì lấy từ các tài liệu tham chiếu**
- LiteLLM: request path không bao giờ chạm database; usage đi vào các queue trong bộ nhớ có giới hạn, được tổng hợp trước theo key theo ngày, và được ghi theo batch định kỳ bằng upsert cộng dồn; các dòng được sắp xếp trước khi upsert để các pod đồng thời lock theo cùng một thứ tự; log thô có thể bị bỏ khi chịu áp lực còn aggregate vẫn được giữ; người dùng không phải admin bị ép dùng user ID của chính mình. `[ref: litellm/litellm/litellm_core_utils/logging_worker.py, litellm/litellm/proxy/db/db_spend_update_writer.py, litellm/litellm/proxy/db/db_transaction_queue/daily_spend_update_queue.py, litellm/litellm/proxy/schema.prisma (LiteLLM_SpendLogs, LiteLLM_DailyUserSpend)]`
- OmniRoute: ép `stream_options.include_usage` trên stream; ước lượng usage khi provider không trả về và gắn nhãn là ước lượng; bố cục dashboard. `[ref: OmniRoute/open-sse/utils/usageTracking.ts, OmniRoute/open-sse/utils/finalizeStreamingUsage.ts, OmniRoute/src/shared/components/UsageAnalytics.tsx]`
- Cố ý **không** lấy từ OmniRoute: mỗi request một lệnh insert database đồng bộ, và tính lại chi phí theo giá hiện tại tại thời điểm đọc.

---

## 3. Kiến trúc

```
HTTP request / background job
   │  đặt UsageContext { userId, ragRequestId }      (AsyncLocalStorage)
   ▼
application code ──► shared LLM client wrapper ──► provider (OpenAI SDK)
                          │ sau mỗi call: recorder.record(event)
                          ▼          đồng bộ, không I/O, không bao giờ throw
                    UsageRecorder (mỗi process, trong bộ nhớ)
                      ├─ rawEvents[]   có giới hạn
                      └─ aggregates    Map với key (date, user, model, callType)
                          │ mỗi 5 s, hoặc khi rawEvents đạt 5.000
                          ▼
                    Flusher ──► pg pool riêng (2 connection)
                          một transaction cho mỗi batch:
                            INSERT usage_event …            (raw, lưu ngắn hạn)
                            INSERT usage_daily … ON CONFLICT DO UPDATE  (cộng dồn)

Dashboard UI ──► /api/usage/* ──► chỉ đọc usage_daily ──► PostgreSQL
```

Các thành phần:

| Thành phần | Trách nhiệm |
|---|---|
| UsageContext | Mang `userId` và `ragRequestId` qua code bất đồng bộ |
| LLM client wrapper | Trích xuất usage từ mọi call và chuyển một event cho recorder |
| UsageRecorder | Giữ event và aggregate trong bộ nhớ, có giới hạn |
| Flusher | Định kỳ ghi một batch vào PostgreSQL, retry, xử lý shutdown |
| Price table | Giá model, giữ trong bộ nhớ, dùng để tính giá cho từng event lúc ghi nhận |
| Maintenance job | Tạo và xóa các partition của bảng raw |
| Usage API | Các endpoint đọc cho dashboard, có phân quyền |
| Dashboard UI | Các trang "Mức sử dụng của tôi" và "Mức sử dụng hệ thống" |

---

## 4. Thu thập (Capture)

### 4.1 UsageContext
- **FR-CAP-01.** Ứng dụng MUST cung cấp một `UsageContext` được triển khai bằng `AsyncLocalStorage` của Node, chứa `userId` (string hoặc null), `ragRequestId` (UUID) và một cờ có thể thay đổi `requestCounted` (boolean, ban đầu là false).
- **FR-CAP-02.** Entry point xử lý một hành động của người dùng MUST khởi tạo một context, với `userId` lấy từ session đã xác thực và một `ragRequestId` mới. Với HTTP và SSE thông thường, đó là request middleware. Nếu chat chạy qua WebSocket, context được khởi tạo cho mỗi message câu hỏi nhận được, không phải cho mỗi connection.
- **FR-CAP-03.** Các background job runner (ingestion tài liệu, re-indexing và tương tự) MUST khởi tạo một context cho mỗi job. `userId` là người dùng đã kích hoạt job, được mang trong job payload. Các job không có người dùng kích hoạt dùng `userId = null`. Mỗi job có một `ragRequestId` mới.
- **FR-CAP-04.** `userId` MUST chỉ đến từ session phía server hoặc job payload, không bao giờ từ header hay trường body do client gửi.
- **FR-CAP-05.** Nếu một LLM call xảy ra mà không có context, event vẫn MUST được ghi nhận với `userId = null` và `ragRequestId = null`, và bộ đếm `usage_events_without_context_total` MUST được tăng.
- `userId = null` được lưu dưới giá trị dành riêng `__system__` (xem §6).

### 4.2 Hành vi của wrapper
- **FR-CAP-10.** Việc thu thập usage MUST nằm trong shared LLM client hiện có của ứng dụng. Code gọi model chat hoặc embedding mà không đi qua shared client là một lỗi cần sửa, không phải điểm thu thập thứ hai.
- **FR-CAP-10a.** Nếu một số lệnh gọi model không thể đi qua OpenAI SDK client (rerank nhiều khả năng là trường hợp này, vì SDK không có method rerank), thì HTTP client thực hiện các lệnh gọi đó MUST tạo cùng một usage event và gọi cùng `recorder.record`. Chỉ có một recorder, bất kể có bao nhiêu client.
- **FR-CAP-10b.** Wrapper MUST giữ nguyên bề mặt SDK mà các caller hiện có đang dùng (ví dụ `.stream()`, `finalChatCompletion()`, `tee()`, `toReadableStream()`, `controller.abort()`). Người triển khai MUST liệt kê các tính năng SDK được dùng trong ứng dụng trước khi chọn cách wrap. Nếu ứng dụng dùng Responses API, usage được đọc từ `input_tokens`, `output_tokens`, `input_tokens_details.cached_tokens` và `output_tokens_details.reasoning_tokens`.
- **FR-CAP-11.** Với mọi LLM call, dù thành công hay thất bại, wrapper MUST tạo đúng một usage event (§4.4) và gọi `recorder.record(event)` đúng một lần.
- **FR-CAP-12.** `record` MUST được gọi sau khi response (hoặc phần kết thúc của stream) đã sẵn sàng cho code path của caller, và MUST NOT được await.
- **FR-CAP-13.** Toàn bộ bước thu thập MUST được bọc sao cho mọi exception đều bị bắt, được đếm trong `usage_capture_errors_total`, và không được throw lại (AR-1).
- **FR-CAP-14.** Call không streaming: lấy số token từ `response.usage`.
- **FR-CAP-15.** Call embedding: lấy `usage.prompt_tokens` làm input token; output token là 0.
- **FR-CAP-16.** Rerank hoặc các call khác mà response không có token usage: ghi nhận event với mọi số token bằng 0 và `usageSource = 'none'`, để số lượng call vẫn đúng.
- **FR-CAP-17.** Call thất bại: ghi nhận event với `status = 'error'`, số token bằng 0, `usageSource = 'none'`.

### 4.3 Streaming
- **FR-CAP-20.** Với chat completion dạng streaming, wrapper MUST đặt `stream_options.include_usage = true` trên request gửi đi, trừ khi backend nằm trong `USAGE_STREAM_USAGE_DISABLED_BASE_URLS` (mặc định rỗng). Các backend từ chối option này (một số server tự host tương thích OpenAI) được đưa vào danh sách đó và chuyển sang ước lượng (FR-CAP-23). Người triển khai MUST kiểm tra mọi backend mà ứng dụng được cấu hình trước khi rollout.
- **FR-CAP-21.** Nếu bản thân caller không yêu cầu `include_usage`, wrapper MUST NOT chuyển chunk chỉ chứa usage (chunk cuối có mảng `choices` rỗng) cho caller. Các caller hiện có đọc `choices[0]` phải tiếp tục hoạt động không đổi.
- **FR-CAP-22.** Wrapper MUST đọc usage từ bất kỳ chunk nào có trường `usage` khác null (chunk cuối cùng thắng) và ghi nhận event khi stream kết thúc. Chỉ các chunk có mảng `choices` rỗng bị giữ lại theo FR-CAP-21; chunk có cả `choices` và `usage` được chuyển tiếp.
- **FR-CAP-23.** Nếu stream kết thúc mà không có chunk usage (client ngắt kết nối, abort, provider không hỗ trợ option), wrapper MUST ghi nhận một event ước lượng:
  - `outputTokens = ceil(số ký tự văn bản nhận được / 4)`,
  - `inputTokens = ceil(số ký tự của các message trong request / 4)`,
  - `usageSource = 'estimated'`,
  - `status = 'aborted'` nếu stream bị cắt ngang, ngược lại là `'ok'`.
- **FR-CAP-24.** Wrapper MUST ghi nhận đúng một event cho mỗi stream, tại thời điểm nào xảy ra trước trong các trường hợp sau: kết thúc bình thường, lỗi, consumer gọi `return()` của iterator (một lệnh `break`), hoặc `AbortSignal` của request được kích hoạt. Chỉ dùng khối `finally` là không đủ, vì nó không chạy khi consumer đơn giản là ngừng gọi `next()`; abort signal xử lý trường hợp đó.
- **FR-CAP-24a.** Code phục vụ một câu trả lời dạng stream cho client MUST abort LLM call khi client ngắt kết nối. Một stream bị bỏ dở mà không có abort, không có `return()` và không kết thúc thì không được ghi nhận; điều này được chấp nhận.
- **FR-CAP-25.** Công việc thêm cho mỗi chunk của wrapper MUST là O(1): kiểm tra trường `usage` và cộng độ dài text của delta vào một bộ đếm. MUST NOT giữ toàn bộ chunk trong bộ nhớ.

Phép chia cho 4 là một heuristic thô **(người viết spec tự quyết)**. Các event ước lượng được đếm riêng để dashboard có thể hiển thị bao nhiêu phần của tổng là ước lượng.

### 4.4 Usage event

| Trường | Kiểu | Ghi chú |
|---|---|---|
| `id` | UUID | Được tạo trong wrapper |
| `createdAt` | timestamp | Thời điểm call kết thúc |
| `userId` | string hoặc null | Từ context |
| `ragRequestId` | UUID hoặc null | Từ context |
| `firstInRequest` | boolean | True với event đầu tiên được ghi nhận trong một context; wrapper đặt `requestCounted = true` trên context khi phát ra event này |
| `callType` | enum | `chat`, `embedding`, `rerank`, `other` |
| `model` | string | Tên model gửi tới provider |
| `inputTokens` | integer | `prompt_tokens`; bao gồm cached token |
| `cachedInputTokens` | integer | `prompt_tokens_details.cached_tokens`, nếu không có thì 0 |
| `outputTokens` | integer | `completion_tokens`; bao gồm reasoning token |
| `reasoningTokens` | integer | `completion_tokens_details.reasoning_tokens`, nếu không có thì 0 |
| `usageSource` | enum | `provider`, `estimated`, `none` |
| `status` | enum | `ok`, `error`, `aborted` |
| `streamed` | boolean | |
| `latencyMs` | integer | Thời gian thực (wall time) của call |

`callType` được đặt theo method của wrapper được dùng (chat, embedding, v.v.). Nhãn chi tiết hơn như "query rewrite" không bắt buộc trong v1.

---

## 5. Buffer và flush

### 5.1 Recorder
- **FR-BUF-01.** Mỗi process Node.js có một `UsageRecorder`. Nó giữ:
  - `rawEvents`: một mảng, dung lượng `USAGE_RAW_BUFFER_MAX` (mặc định 50.000 event);
  - `aggregates`: một `Map` từ key `(usageDate, userId, model, callType)` tới các bộ đếm, dung lượng `USAGE_AGG_KEYS_MAX` (mặc định 50.000 key).
- **FR-BUF-02.** `record(event)` MUST đồng bộ, không thực hiện I/O và không bao giờ throw. Nó làm ba việc:
  1. tính chi phí của event từ price table trong bộ nhớ (§7);
  2. cộng các bộ đếm và chi phí của event vào entry aggregate tương ứng (tạo entry nếu cần);
  3. push event vào `rawEvents` nếu còn chỗ.
- **FR-BUF-02a.** Khi `rawEvents` vượt `USAGE_FLUSH_THRESHOLD`, `record` yêu cầu flusher flush sớm. Yêu cầu này là idempotent và lập lịch tối đa một callback trì hoãn cho mỗi chu kỳ flush; bản thân `record` không bao giờ chạy flush.
- **FR-BUF-03.** Nếu `rawEvents` đầy, raw event bị bỏ và `usage_raw_dropped_total` được tăng. Aggregate vẫn được cập nhật. Vì vậy tổng trên dashboard vẫn đúng khi raw event bị bỏ.
- **FR-BUF-04.** Nếu `aggregates` đã đạt dung lượng tối đa và event cần một key mới, toàn bộ event bị bỏ và `usage_agg_dropped_total` được tăng. Điều này chỉ xảy ra khi database không truy cập được trong thời gian dài.
- **FR-BUF-05.** `usageDate` là ngày theo lịch của `createdAt` trong **múi giờ báo cáo**, tức là múi giờ mà process của server đang chạy (thiết lập của hệ điều hành hoặc `TZ` của ứng dụng). Không hard-code tên múi giờ nào trong code, SQL hay migration (quyết định của chủ dự án). Recorder MUST tính `usageDate` mà không tạo formatter cho mỗi event (cache ngày hiện tại và thời điểm nó chuyển sang ngày mới).
- **FR-BUF-05a.** Mọi pod của ứng dụng MUST chạy cùng một múi giờ, nếu không cùng một thời điểm sẽ rơi vào các bucket ngày khác nhau. Khi khởi động, mỗi process ghi log múi giờ của nó.
- **FR-BUF-05b.** Bucket theo ngày được cố định tại thời điểm ghi. Đổi múi giờ server sau này không phân bucket lại lịch sử.
- **FR-BUF-06.** Khi `USAGE_RAW_ENABLED = false`, raw event không bao giờ được đưa vào buffer hay ghi; chỉ aggregate được ghi.

### 5.2 Flusher
- **FR-BUF-10.** Một lần flush bắt đầu sau mỗi `USAGE_FLUSH_INTERVAL_MS` (mặc định 5.000) cộng thêm jitter ngẫu nhiên 0 đến 1.000 ms, hoặc ngay khi `rawEvents` đạt `USAGE_FLUSH_THRESHOLD` (mặc định 5.000), tùy điều kiện nào đến trước. Timer MUST được `unref`.
- **FR-BUF-11.** Mỗi process chỉ chạy tối đa một flush tại một thời điểm.
- **FR-BUF-12.** Một flush lấy `rawEvents` và `aggregates` hiện tại rồi thay chúng bằng các cấu trúc rỗng trong một bước đồng bộ, để `record` không bao giờ bị flush chặn.
- **FR-BUF-13.** Flusher không tính chi phí. Mỗi event được tính giá một lần, trong `record`, và các entry aggregate mang theo tổng. Do đó một entry aggregate có thể trải qua một lần đổi giá mà vẫn đúng.
- **FR-BUF-14.** Flusher dùng `pg` pool riêng với `max = USAGE_PG_POOL_MAX` (mặc định 2) (AR-5). Mỗi transaction bắt đầu bằng `SET LOCAL statement_timeout = '5s'`, cách này cũng hoạt động phía sau PgBouncer ở chế độ transaction.
- **FR-BUF-15.** Một batch được ghi trong **một transaction**: raw insert (§6.4) và aggregate upsert (§6.5) được commit cùng nhau hoặc không gì cả. Một batch lỗi trước khi `COMMIT` được gửi đi thì chưa thay đổi gì và có thể retry an toàn.
- **FR-BUF-15a.** Nếu lỗi xảy ra trong lúc chờ phản hồi `COMMIT` (ví dụ connection bị đứt), kết quả là không xác định. Batch MUST NOT được retry hay merge trở lại; nó bị loại bỏ và `usage_flush_ambiguous_total` được tăng. Trường hợp hiếm này có thể mất một batch nhưng không bao giờ đếm trùng. Giao hàng đúng một lần (exactly-once) cần một bảng ledger cho batch và không được xây trong v1.
- **FR-BUF-15b.** Nếu raw insert lỗi vì không có partition cho một dòng (SQLSTATE `23514`), flusher retry batch một lần với các dòng raw đã bị loại, chỉ ghi aggregate, và cộng các dòng đã loại vào `usage_raw_dropped_total`.
- **FR-BUF-16.** Các batch lớn hơn 1.000 dòng raw hoặc 500 dòng aggregate MUST được tách thành nhiều statement bên trong transaction. Flusher MUST nhường event loop giữa các statement (`await` trên mỗi query là đủ) và MUST NOT dựng một chuỗi SQL với hàng nghìn placeholder; hãy truyền các mảng theo cột và dùng `unnest`.
- **FR-BUF-17.** Khi lỗi, flusher rollback và retry tối đa 3 lần với exponential backoff có jitter (khoảng 1 s, 2 s, 4 s). Deadlock (`40P01`) và serialization failure (`40001`) được retry theo cách tương tự.
- **FR-BUF-18.** Nếu mọi lần retry đều thất bại, batch được merge trở lại vào các cấu trúc đang dùng: bộ đếm aggregate được cộng ngược vào `aggregates` (tuân theo FR-BUF-04), và raw event được đặt lại vào `rawEvents` chừng nào còn chỗ (phần còn lại bị bỏ và được đếm). `usage_flush_failures_total` được tăng. Lần flush theo lịch tiếp theo sẽ thử lại.
- **FR-BUF-19.** Khi nhận `SIGTERM` hoặc shutdown êm, process MUST chạy một flush cuối cùng với deadline 10 s trước khi thoát.
- **FR-BUF-20.** Một crash đột ngột chỉ mất tối đa các event được ghi nhận kể từ lần flush thành công gần nhất. Điều này được chấp nhận (§1.1).

### 5.3 Các trường hợp mất dữ liệu
Chủ dự án đã xem xét bảng này và chấp nhận (đã xác nhận phương án A).

| Tình huống | Cách xử lý | Dữ liệu bị mất |
|---|---|---|
| Database chậm hoặc ngừng trong thời gian ngắn | Retry, sau đó merge trở lại vào bộ nhớ (FR-BUF-17, FR-BUF-18) | Không mất gì, nếu database phục hồi trước khi bộ nhớ đầy |
| Raw buffer đầy | Bỏ raw event, giữ aggregate (FR-BUF-03) | Chỉ mất chi tiết từng call; tổng trên dashboard vẫn đúng |
| Pod dừng êm | Flush cuối (FR-BUF-19) | Không mất gì |
| Pod bị kill đột ngột | Không thể xử lý | Tối đa một flush interval của pod đó |
| Mất connection trong lúc `COMMIT` | Loại bỏ batch, không retry (FR-BUF-15a) | Có thể mất một batch của một pod; hiếm |
| Database ngừng quá lâu đến mức aggregate map đầy | Bỏ các event mới (FR-BUF-04) | Mọi thứ cho đến khi database hoạt động lại |

Mỗi trường hợp mất dữ liệu đều tăng một bộ đếm (NFR-07). Các bộ đếm cho biết số event bị mất, không cho biết token của người dùng nào. v1 không có cơ chế khôi phục dữ liệu đã mất và không có cảnh báo tự động.

### 5.4 Vì sao có hai cấu trúc
Raw buffer lớn theo từng event và có thể tăng nhanh; aggregate map thì nhỏ và bị giới hạn bởi số tổ hợp (user, model, call type) khác nhau trong một ngày. Tách riêng hai cấu trúc nghĩa là áp lực bộ nhớ chỉ làm mất chi tiết kiểm toán, không làm mất tổng. `[ref: LiteLLM reduces rows to accounting-only before dropping, litellm/litellm/proxy/utils.py enqueue_spend_logs]`

---

## 6. Lưu trữ

### 6.1 `usage_event` (raw, lưu ngắn hạn)

| Cột | Kiểu | Ghi chú |
|---|---|---|
| `id` | uuid | |
| `created_at` | timestamptz | Partition key |
| `usage_date` | date | Theo múi giờ báo cáo |
| `user_id` | text NOT NULL | `__system__` khi không có người dùng |
| `rag_request_id` | uuid NULL | |
| `call_type` | text NOT NULL | |
| `model` | text NOT NULL | |
| `input_tokens`, `cached_input_tokens`, `output_tokens`, `reasoning_tokens` | integer NOT NULL | |
| `cost_usd` | numeric(18,8) NOT NULL | |
| `price_missing` | boolean NOT NULL | True khi không tìm thấy giá cho model |
| `usage_source` | text NOT NULL | |
| `status` | text NOT NULL | |
| `streamed` | boolean NOT NULL | |
| `latency_ms` | integer NOT NULL | |

- **FR-DB-01.** Primary key `(id, created_at)`. Bảng được range-partition theo `created_at`, mỗi ngày một partition (ranh giới theo UTC).
- **FR-DB-02.** Index: `(user_id, created_at)` và `(rag_request_id)`.
- **FR-DB-03.** Không cột nào được chứa nội dung prompt, completion hay tài liệu (AR-3).
- **FR-DB-04.** Các thời điểm được lưu dạng `timestamptz` và được đọc ra theo múi giờ cấu hình của database. `usage_date` là giá trị duy nhất do ứng dụng chia bucket (FR-BUF-05).

### 6.2 `usage_daily` (aggregate, giữ vô thời hạn)

| Cột | Kiểu | Ghi chú |
|---|---|---|
| `usage_date` | date | Theo múi giờ báo cáo |
| `user_id` | text | `__system__` khi không có người dùng |
| `model` | text | |
| `call_type` | text | |
| `calls` | bigint | Tất cả các call |
| `error_calls` | bigint | `status = 'error'` |
| `estimated_calls` | bigint | `usage_source = 'estimated'` |
| `rag_requests` | bigint | Tổng của `firstInRequest` |
| `input_tokens`, `cached_input_tokens`, `output_tokens`, `reasoning_tokens` | bigint | |
| `cost_usd` | numeric(18,8) | |
| `price_missing_calls` | bigint | Số call không tìm thấy giá |

- **FR-DB-10.** Primary key `(usage_date, user_id, model, call_type)`. Cả bốn cột đều NOT NULL.
- **FR-DB-11.** Index bổ sung `(user_id, usage_date)`.
- **FR-DB-12.** Dashboard chỉ đọc bảng này.
- `rag_requests` cộng trên mọi dòng của một người dùng trong một ngày cho ra số RAG request đã thực hiện ít nhất một LLM call, vì đúng một event cho mỗi request mang `firstInRequest`.

### 6.3 `model_price`

| Cột | Kiểu |
|---|---|
| `model` | text |
| `effective_from` | timestamptz |
| `input_per_mtok_usd` | numeric(12,6) |
| `cached_input_per_mtok_usd` | numeric(12,6) NULL (nếu NULL thì dùng giá input) |
| `output_per_mtok_usd` | numeric(12,6) |

Primary key `(model, effective_from)`. Giá tính theo một triệu token.

### 6.4 Raw insert
- **FR-DB-20.** `INSERT … SELECT * FROM unnest(…)` nhiều dòng với `ON CONFLICT DO NOTHING`, để một batch được retry không tạo ra dòng trùng.

### 6.5 Aggregate upsert
- **FR-DB-30.** `INSERT … SELECT * FROM unnest(…) ON CONFLICT (usage_date, user_id, model, call_type) DO UPDATE SET <counter> = usage_daily.<counter> + EXCLUDED.<counter>` cho mọi cột counter.
- **FR-DB-31.** Các dòng aggregate của một batch MUST được sắp xếp theo primary key **một lần, trên toàn batch**, rồi mới tách thành các statement theo đúng thứ tự đó, để các pod đồng thời lấy row lock theo cùng một thứ tự trong suốt transaction. `[ref: litellm/litellm/proxy/db/db_spend_update_writer.py _update_daily_spend]`

### 6.6 Retention và partition
- **FR-DB-40.** Một maintenance job chạy khi process khởi động rồi mỗi ngày một lần. Nó tạo các partition của `usage_event` cho hôm nay và 7 ngày tiếp theo, và xóa các partition cũ hơn `USAGE_RAW_RETENTION_DAYS` (mặc định 30).
- **FR-DB-41.** Mỗi lần chỉ một pod chạy job, được bảo vệ bằng `pg_try_advisory_xact_lock` bên trong transaction của job (phạm vi transaction, nên hoạt động phía sau PgBouncer). Job là idempotent.
- **FR-DB-42.** Không có default partition. PostgreSQL từ chối tạo một partition khi default partition đang chứa các dòng thuộc về nó, và các dòng trong default partition thoát khỏi retention. Partition bị thiếu được xử lý bởi FR-BUF-15b.
- **FR-DB-43.** `usage_daily` không bao giờ bị dọn trong v1.

Ghi chú định cỡ: với mức đỉnh của trần thiết kế kéo dài 8 giờ mỗi ngày, `usage_event` nhận khoảng 58 triệu dòng mỗi ngày; với mức đỉnh hiện tại (§1.5), khoảng 23 triệu. Với retention 30 ngày, đó là hàng trăm triệu dòng, nên dung lượng đĩa cho `usage_event` phải được tính từ mức trung bình ngày thực tế, không phải mức đỉnh. Các operator không cần chi tiết kiểm toán từng call nên đặt `USAGE_RAW_ENABLED = false` hoặc retention ngắn. `usage_daily` tăng tối đa (số người dùng hoạt động × số model × số call type) dòng mỗi ngày.

---

## 7. Chi phí

- **FR-COST-01.** Mỗi process nạp `model_price` vào bộ nhớ khi khởi động và nạp lại mỗi 5 phút, ngoài request path. `record` chỉ đọc bản sao trong bộ nhớ.
- **FR-COST-01a.** `model_price.model` được so khớp với đúng chuỗi model mà ứng dụng gửi tới provider. Với Azure OpenAI đó là tên deployment, nên giá được seed theo từng tên deployment.
- **FR-COST-02.** Giá của một event là dòng của `model` đó có `effective_from` mới nhất không muộn hơn `createdAt` của event.
- **FR-COST-03.** Công thức chi phí:
  `cost = ((inputTokens − cachedInputTokens) × input + cachedInputTokens × cachedInput + outputTokens × output) / 1,000,000`.
  Reasoning token đã nằm trong `outputTokens` và không bị tính thêm lần nữa.
- **FR-COST-04.** Nếu không có dòng giá nào khớp, chi phí là 0, `price_missing` là true trên dòng raw, và `price_missing_calls` được tăng trên aggregate.
- **FR-COST-05.** Chi phí được lưu tại thời điểm ghi và không bao giờ được tính lại khi dashboard đọc. Một lần đổi giá sau này không làm thay đổi báo cáo trong quá khứ.
- **FR-COST-06.** v1 đi kèm một migration seed giá cho các model mà ứng dụng đang dùng. Việc đổi giá được thực hiện bằng cách insert dòng vào database **(người viết spec tự quyết; v1 không có giao diện chỉnh giá)**.
- Mọi chi phí hiển thị trên UI được gắn nhãn là ước tính.
- **FR-COST-07.** Chỉ admin thấy chi phí (quyết định của chủ dự án). Xem FR-API-08.

---

## 8. API đọc

Tất cả endpoint do ứng dụng RAG phục vụ và dùng xác thực session hiện có của nó. Tất cả trả về JSON trừ khi nêu khác. Ngày có dạng `YYYY-MM-DD` theo múi giờ báo cáo, bao gồm cả hai đầu.

### 8.1 Các endpoint

| Method và path | Ai | Trả về |
|---|---|---|
| `GET /api/usage/me/summary` | Mọi người dùng đã đăng nhập | Tóm tắt cho người gọi |
| `GET /api/usage/admin/summary` | Admin | Tóm tắt cho toàn hệ thống |
| `GET /api/usage/admin/users` | Admin | Bảng xếp hạng theo người dùng, có phân trang |
| `GET /api/usage/admin/users/{userId}/summary` | Admin | Tóm tắt cho một người dùng |
| `GET /api/usage/admin/export.csv` | Admin | Bảng xếp hạng của khoảng thời gian dưới dạng CSV |

Các query parameter chung cho các summary: `from`, `to` (bắt buộc), `granularity` = `day` \| `month` \| `year` (mặc định `day`), `model` (bộ lọc tùy chọn).

Response của summary:

```json
{
  "range": { "from": "2026-11-04", "to": "2026-12-03", "granularity": "day" },
  "totals":   { "inputTokens": 0, "cachedInputTokens": 0, "outputTokens": 0, "totalTokens": 0,
                "calls": 0, "errorCalls": 0, "estimatedCalls": 0, "priceMissingCalls": 0,
                "ragRequests": 0, "costUsd": "0.00", "activeUsers": 0 },
  "previous": { "totalTokens": 0, "costUsd": "0.00", "ragRequests": 0 },
  "series":     [ { "bucket": "2026-11-04", "inputTokens": 0, "outputTokens": 0, "costUsd": "0.00" } ],
  "byModel":    [ { "model": "…", "calls": 0, "inputTokens": 0, "outputTokens": 0, "costUsd": "0.00" } ],
  "byCallType": [ { "callType": "chat", "totalTokens": 0, "costUsd": "0.00" } ]
}
```

- `totalTokens = inputTokens + outputTokens`.
- `previous` bao phủ khoảng thời gian có cùng độ dài ngay trước `from`.
- `activeUsers` chỉ có trong summary hệ thống của admin: số người dùng phân biệt có ít nhất một call trong khoảng thời gian, không tính `__system__`.
- `bucket` là một ngày với `day`, `YYYY-MM` với `month`, `YYYY` với `year`.

Các parameter của ranking: `from`, `to`, `sort` = `tokens` \| `cost` \| `requests` (mặc định `tokens`), `order` = `desc` \| `asc` (mặc định `desc`), `search` (khớp tên hoặc email người dùng), `page` (mặc định 1), `pageSize` (mặc định 50, tối đa 200).

Response của ranking: `{ "items": [ { "userId", "displayName", "department", "totalTokens", "ragRequests", "costUsd" } ], "page", "pageSize", "total" }`. `department` chỉ được đưa vào nếu user directory của ứng dụng có trường như vậy; nếu không thì bỏ trường này và cột tương ứng trên UI.

### 8.2 Các quy tắc
- **FR-API-01.** `/api/usage/me/*` MUST lấy user ID chỉ từ session. Nó không nhận parameter user ID nào (AR-4).
- **FR-API-08.** `/api/usage/me/summary` MUST NOT trả về bất kỳ chi phí nào: các trường `costUsd` và `priceMissingCalls` bị bỏ khỏi `totals`, `previous`, `series`, `byModel` và `byCallType`. Server phải bỏ các trường này; chỉ ẩn trên UI là không đủ.
- **FR-API-02.** `/api/usage/admin/*` MUST yêu cầu vai trò administrator hiện có của ứng dụng và trả về 403 nếu không có.
- **FR-API-03.** Tất cả endpoint chỉ đọc `usage_daily`, cộng với user directory để lấy tên trong ranking.
- **FR-API-03a.** Nếu user directory là một bảng trong cùng database PostgreSQL, ranking join tới nó. Nếu nó nằm bên ngoài (identity provider, LDAP, service khác), ranking được sắp xếp và phân trang chỉ trên `usage_daily` và tên chỉ được phân giải cho trang trả về; `search` trước tiên phân giải các user ID khớp từ directory (giới hạn 1.000) rồi lọc theo chúng. Người triển khai MUST tìm hiểu trường hợp nào áp dụng trước khi lập kế hoạch cho ranking.
- **FR-API-04.** `from`/`to` được validate: `from ≤ to`, và khoảng thời gian tối đa 366 ngày với `day`, 5 năm với `month` và `year`. Đầu vào không hợp lệ trả về 400.
- **FR-API-05.** Response summary và ranking của admin MUST được cache trong Redis 60 s, với key là toàn bộ tập parameter. Response của `me` không được cache.
- **FR-API-06.** Xếp hạng người dùng có mức sử dụng bằng 0 trong khoảng thời gian nằm ngoài phạm vi: thứ tự tăng dần liệt kê những người dùng ít hoạt động nhất **trong số những người có bất kỳ mức sử dụng nào**. **(người viết spec tự quyết)**
- **FR-API-07.** CSV export chứa cùng các cột với ranking, tất cả các dòng trong khoảng thời gian, không phân trang, giới hạn 100.000 dòng.

`ponytail:` các query toàn hệ thống tổng hợp `usage_daily` theo yêu cầu. Nếu một query toàn hệ thống cho một năm vượt NFR-06 ở khối lượng dữ liệu thực, hãy thêm một rollup `usage_daily_system` với key `(usage_date, model, call_type)`, được upsert trong cùng transaction flush.

---

## 9. Giao diện người dùng

Hai trang trong ứng dụng RAG. Chủ dự án đã xem bố cục bên dưới và chấp nhận mà không thay đổi.

### 9.1 "Mức sử dụng của tôi" (mọi người dùng đã đăng nhập)

```
[Hôm nay][7 ngày][30 ngày][Tháng này][Năm nay][Tùy chọn…]      [Nhóm theo: Ngày ▾][Model: tất cả ▾]

┌ Tổng token ──┐ ┌ Input / Output ──┐ ┌ RAG request ───┐
│ 1.84M  ▲12%  │ │ 1.52M / 0.32M    │ │ 612            │
│ so với kỳ    │ │ cached: 0.41M    │ │ ~3.0K tok/req  │
│ trước        │ │                  │ │                │
└──────────────┘ └──────────────────┘ └────────────────┘

┌ Token theo bucket (xếp chồng: input, output) ───┐ ┌ Theo loại call ─┐
│  biểu đồ cột                                    │ │ Chat       71%  │
│                                                 │ │ Embedding  18%  │
│                                                 │ │ Rerank      6%  │
└─────────────────────────────────────────────────┘ │ Khác        5%  │
                                                    └─────────────────┘
┌ Theo model ─────────────────────────────────────────────────────────┐
│ Model | Số call | Input | Output                                    │
└─────────────────────────────────────────────────────────────────────┘
```

### 9.2 "Mức sử dụng hệ thống" (chỉ admin)

```
[Hôm nay][7 ngày][30 ngày][Tháng này][Năm nay][Tùy chọn…]   [Nhóm theo ▾][Model ▾][Xuất CSV]

┌ Tổng token ──┐ ┌ Chi phí ước tính ┐ ┌ Người dùng hoạt động ┐ ┌ RAG request ───┐
│ 412M   ▲7%   │ │ $1,286  ▲5%      │ │ 3,418                │ │ 148K           │
│              │ │                  │ │                      │ │ lỗi: 0.6%      │
└──────────────┘ └──────────────────┘ └──────────────────────┘ └────────────────┘

┌ Token và chi phí theo bucket ───────────────────┐ ┌ Chi phí theo model ┐
│  biểu đồ cột                                    │ │ bảng               │
└─────────────────────────────────────────────────┘ └────────────────────┘

┌ Xếp hạng người dùng  [tìm kiếm…]   sắp xếp được: token / request / chi phí ┐
│ # | Người dùng | Phòng ban | ▇▇▇▇▇▇ | Token | Request | Chi phí             │
│ bấm vào một dòng → xem "Mức sử dụng của tôi" của người dùng đó (admin, chỉ đọc) │
│ phân trang                                                                  │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 9.3 Các yêu cầu
- **UI-01.** Các khoảng thời gian có sẵn: Hôm nay, 7 ngày, 30 ngày (mặc định), Tháng này, Năm nay, Tùy chọn. "Nhóm theo" có Ngày, Tháng, Năm; mặc định là Ngày cho khoảng tới 92 ngày và Tháng cho khoảng lớn hơn.
- **UI-02.** Khoảng thời gian, cách nhóm và bộ lọc model đã chọn được giữ trong query string của URL để có thể chia sẻ và tải lại một view.
- **UI-03.** Các KPI card hiển thị mức thay đổi so với kỳ trước khi `previous` khác 0.
- **UI-04.** Con số "lỗi" là `errorCalls / calls`.
- **UI-05.** Khi `estimatedCalls > 0`, các card token hiển thị ghi chú "bao gồm N call ước lượng". Khi `priceMissingCalls > 0`, card chi phí hiển thị cảnh báo "N call không có giá; chi phí bị thấp hơn thực tế". Trang admin liệt kê các model bị ảnh hưởng.
- **UI-06.** Chi phí được gắn nhãn "Chi phí ước tính" ở mọi nơi nó xuất hiện. Chi phí chỉ xuất hiện trên các màn hình admin: trang "Mức sử dụng hệ thống" và màn hình admin xem một người dùng (UI-08), màn hình này thêm card "Chi phí ước tính" và cột "Chi phí" vào bố cục §9.1. Trang "Mức sử dụng của tôi" không hiển thị chi phí.
- **UI-07.** Trang Mức sử dụng hệ thống và mục điều hướng của nó không được render với người dùng không phải admin. Điều này là bổ sung cho FR-API-02, không phải thay thế.
- **UI-08.** Bấm vào một dòng ranking mở cùng bố cục như §9.1 cho người dùng đó, lấy dữ liệu từ `/api/usage/admin/users/{userId}/summary`, với tên người dùng trong tiêu đề.
- **UI-09.** Trạng thái rỗng, đang tải và lỗi được hiển thị cho mọi card, biểu đồ và bảng. Biểu đồ có văn bản thay thế (các bảng bên dưới chứa cùng dữ liệu), và mọi điều khiển đều thao tác được bằng bàn phím.
- **UI-10.** Các số được viết tắt (K, M, B) và giá trị chính xác có thể xem khi hover hoặc focus.
- **UI-11.** Các trang dùng UI framework, component library và chart library hiện có của ứng dụng RAG. Nếu ứng dụng chưa có chart library, người triển khai chọn một thư viện và nêu rõ lựa chọn đó.

Dữ liệu trên dashboard chậm tối đa một flush interval, cộng tối đa 60 s cache ở các view của admin. UI không cần nói rõ điều này.

---

## 10. Yêu cầu phi chức năng

- **NFR-01.** `recorder.record()` p99 ≤ 50 µs, không I/O và không `await`, đo bằng micro-benchmark 1 triệu lần gọi.
- **NFR-02.** Giữa khi bật và khi tắt việc thu thập usage, độ trễ p95 của một chat request và time to first token của một câu trả lời dạng stream chênh nhau dưới 1 % hoặc 2 ms, lấy giá trị lớn hơn, trong load test ở mức đỉnh tại §1.5.
- **NFR-03.** Event-loop delay p99 do một flush gây ra ≤ 20 ms ở 5.000 event mỗi batch.
- **NFR-04.** Bộ nhớ của recorder có giới hạn: với setting mặc định, tối đa khoảng 100 MB mỗi process trong trường hợp xấu nhất (các buffer đang dùng đầy cộng một batch đang xử lý trong lúc retry), và vài MB trong vận hành bình thường.
- **NFR-05.** Khi PostgreSQL không khả dụng trong 10 phút, các LLM call vẫn tiếp tục bình thường, bộ nhớ nằm trong NFR-04, và tổng aggregate của khoảng thời gian đó đầy đủ sau khi phục hồi (trừ khi FR-BUF-04 bị kích hoạt, và điều đó được đếm).
- **NFR-06.** API đọc p95: ≤ 500 ms cho summary `me`; ≤ 2 s cho summary admin và ranking trên khoảng tới 92 ngày; ≤ 5 s trên một năm. Đo trên tập dữ liệu khớp với §1.5.
- **NFR-07.** Các metric được xuất qua cơ chế metrics hiện có của ứng dụng: `usage_events_recorded_total`, `usage_raw_dropped_total`, `usage_agg_dropped_total`, `usage_events_without_context_total`, `usage_capture_errors_total`, `usage_flush_failures_total`, `usage_flush_ambiguous_total`, `usage_flush_duration_ms`, `usage_buffer_events` (gauge), `usage_agg_keys` (gauge).
- **NFR-08.** Một công tắc tổng `USAGE_ENABLED` (mặc định true). Khi false, `record` trả về ngay và flusher không khởi động.

---

## 11. Kiểm thử nghiệm thu

- **AC-01.** Một chat call không streaming tạo ra một dòng `usage_event` và cộng cùng số token vào dòng `usage_daily` tương ứng trong vòng 2 flush interval.
- **AC-02.** Một streaming chat call mà caller không yêu cầu usage: caller không thấy chunk nào có `choices` rỗng; một event với `usage_source = 'provider'` được ghi nhận.
- **AC-03.** Một streaming call bị abort giữa chừng qua `AbortSignal` của nó, và một call khác mà consumer `break` khỏi vòng lặp: trong mỗi trường hợp có đúng một event với `status = 'aborted'`, `usage_source = 'estimated'`, output token khác 0.
- **AC-04.** Lỗi từ provider: một event với `status = 'error'`; lỗi gốc tới caller không bị thay đổi.
- **AC-05.** Một câu hỏi chat thực hiện một call rewrite, một call embedding và một call trả lời: ba event dùng chung một `rag_request_id`; `rag_requests` tăng đúng 1 cho người dùng và ngày đó.
- **AC-06.** Một job ingestion do người dùng U kích hoạt: các embedding event của nó mang `user_id = U`.
- **AC-07.** Cho `record` throw bên trong (fault injection): LLM call vẫn trả về bình thường; `usage_capture_errors_total` tăng.
- **AC-08.** PostgreSQL bị dừng 2 phút dưới tải rồi khởi động lại: không LLM call nào thất bại; sau khi phục hồi, tổng `usage_daily` bằng số call đã thực hiện.
- **AC-09.** Hai process flush đồng thời cùng các key `(date, user, model, call type)` trong 60 s: không flush nào thất bại vĩnh viễn, và các bộ đếm cuối cùng bằng tổng các event của cả hai process.
- **AC-10.** Một flush bị ép lỗi sau khi các statement chạy nhưng trước commit, rồi được retry: các bộ đếm trong `usage_daily` được cộng một lần, và không có dòng `usage_event` trùng.
- **AC-10a.** Connection bị cắt khi `COMMIT` đang được gửi: batch không được retry, `usage_flush_ambiguous_total` tăng, và không bộ đếm nào bị cộng hai lần.
- **AC-11.** `rawEvents` được làm đầy tới dung lượng tối đa: các event tiếp theo làm tăng `usage_raw_dropped_total`, và token của chúng vẫn tới `usage_daily`.
- **AC-12.** `SIGTERM` khi buffer còn event: chúng có trong database sau khi process thoát.
- **AC-13.** Một model không có dòng giá: chi phí 0, `price_missing_calls` tăng, cảnh báo trên UI xuất hiện.
- **AC-14.** Thêm một dòng giá có `effective_from` muộn hơn: các event trước đó giữ chi phí cũ; các event sau lần nạp lại giá tiếp theo dùng giá mới, kể cả khi cả hai rơi vào cùng một dòng `usage_daily`.
- **AC-15.** Người dùng không phải admin gọi bất kỳ endpoint `/api/usage/admin/*` nào: 403. Người dùng không phải admin không thể lấy dữ liệu của người khác từ `/api/usage/me/summary` bằng bất kỳ parameter nào. Response của `/api/usage/me/summary` không chứa trường chi phí nào.
- **AC-16.** Nhóm theo tháng và năm trả về tổng của các ngày tương ứng.
- **AC-17.** Maintenance job chạy hai lần liên tiếp không thay đổi gì ở lần thứ hai; các partition cũ hơn retention đã biến mất. Khi cố ý thiếu một partition, một flush vẫn ghi được các aggregate và đếm các dòng raw là bị bỏ.
- **AC-18.** Các phép đo NFR-01, NFR-02 và NFR-03 nằm trong giới hạn của chúng.
- **AC-19.** Tìm kiếm trong các bảng usage sau một lần chạy test không thấy văn bản prompt hay completion nào.

---

## 12. Để người triển khai quyết định

Cần kiểm tra trong code của ứng dụng RAG trước khi lập kế hoạch (ứng dụng không nằm trong repo này):
- shared client giao tiếp với những backend và base URL nào, và rerank được gọi như thế nào (FR-CAP-10a, FR-CAP-20);
- các caller dùng những tính năng nào của OpenAI SDK (FR-CAP-10b);
- một câu hỏi chat tới server bằng cách nào và thư viện job nào chạy công việc nền (FR-CAP-02, FR-CAP-03), bao gồm việc thư viện đó có giữ được context `AsyncLocalStorage` hay context phải được tạo lại trong worker từ job payload;
- user directory nằm ở đâu và kiểu của user ID (FR-API-03a).

Các lựa chọn tự do:

- Cách tổ chức file và module, đặt tên, và cách wrapper gắn vào shared client hiện có.
- Công cụ migration và scheduler cho maintenance job: dùng cái ứng dụng đang dùng.
- Cách suy ra `callType` cho từng method của shared client.
- SQL cụ thể, miễn là đáp ứng §6.4, §6.5 và FR-BUF-15/16.
- Loại biểu đồ và phong cách hình ảnh, trong phạm vi §9 và design system của ứng dụng.
- Partition được quản lý bằng SQL viết tay hay bằng `pg_partman`, nếu nó đã được cài sẵn.

## 13. Quyết định của chủ dự án và điểm còn mở

Chủ dự án đã quyết định ngày 2026-12-03:
1. Phương án A (§2), với hành vi mất dữ liệu ở §5.3.
2. Múi giờ: theo server; lưu thời điểm theo cấu hình của database; không hard-code (FR-BUF-05, FR-DB-04).
3. Raw event được giữ 30 ngày (FR-DB-40).
4. Người dùng thường không thấy chi phí; chỉ admin thấy (FR-COST-07, FR-API-08, UI-06).

5. Tải hiện tại: 1 pod backend, khoảng 200 request mỗi giây (§1.5).

Còn mở: không có gì chặn việc triển khai. Các dòng "chưa nêu" ở §1.5 dùng giả định của người viết spec.
