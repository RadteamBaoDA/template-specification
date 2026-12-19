# Tóm tắt hướng cải thiện Rust Lightweight Agent từ Harness²

**Báo cáo tiếng Việt · 19/12/2026 · SPEC-ACHL-001 v1.2 · Thiết kế và kế hoạch triển khai**

Mục tiêu là xây dựng **một Rust Agent gọn nhẹ có thể thực hiện công việc phức tạp bằng model nhỏ, model local hoặc model frontier như OpenAI GPT, Anthropic Claude, Z.ai GLM và DeepSeek**. Agent chạy trong sandbox dùng một lần. Hệ thống học tập trung giúp những lần chạy sau tận dụng được các cải tiến đã kiểm chứng.

**Lightweight mô tả phần mềm agent.** Người dùng có thể chọn model frontier trực tiếp đọc yêu cầu, gọi tool và tạo sản phẩm đầu ra, miễn là tuyến xử lý được doanh nghiệp cho phép.

Chúng ta sẽ giữ những ưu điểm của Rust Agent hiện tại, kế thừa thuật toán của Harness² và bổ sung những khả năng còn thiếu ở cả hai bên.

---

## 1. So sánh trước và sau cải tiến

| Capability | Rust hiện tại | Harness² | Rust sau cải tiến |
|---|:---:|:---:|:---:|
| Native Rust runtime | ✅ | ❌ | ✅ |
| Lightweight binary | ✅ | Phụ thuộc executor | ✅ |
| Streaming và RPC | ✅ | Qua executor | ✅ |
| MCP | ✅ | Qua executor | ✅ |
| Dynamic tool loading | ✅ | Qua executor | ✅ |
| Context compaction | ✅ | Qua executor | ✅ |
| Parallel tool execution | ✅ | Qua executor | ✅ |
| Model frontier làm agent thực thi chính | Có lớp provider | Theo executor và cấu hình | ✅ Ghim từng tuyến đã kiểm chứng |
| Kiểm thử riêng từng model và nghiệp vụ | Chưa đủ | Theo cấu hình nghiên cứu | ✅ Ma trận tối thiểu 25 tổ hợp |
| Dynamic harness theo task | Hạn chế | ✅ | ✅ |
| Optimization theo model nhỏ | Hạn chế | Chưa chứng minh | ✅ Thiết kế |
| Automatic skill improvement | ❌ | ✅ | ✅ |
| Propose–Probe–Compose | ❌ | ✅ | ✅ |
| Cross-task experience | ❌ | ✅ | ✅ |
| Automatic artifact verification | Hạn chế | Benchmark-specific | ✅ |
| Automatic repair | Một phần | Một phần | ✅ |
| Centralized learning | ❌ | Experiment library | ✅ |
| Cross-sandbox learning | ❌ | Hạn chế | ✅ |
| Multi-tenant learning isolation | ❌ | Hạn chế | ✅ |
| Automatic regression testing | ❌ | Hỗ trợ thực nghiệm | ✅ |
| Automatic promotion | ❌ | Hạn chế | ✅ |
| Canary deployment | ❌ | ❌ | ✅ |
| Automatic rollback | ❌ | ❌ | ✅ |
| Enterprise benchmark | ❌ | ❌ | ✅ |

Cột cuối là năng lực **dự kiến sau triển khai**. Dấu ✅ ở cột này thể hiện mục tiêu thiết kế. Việc xác nhận từng API, từng model và hiệu quả thực tế cần kết quả chạy thật.

---

## 2. Mười cải tiến chính

### ① Dynamic Harness — Tự lựa chọn harness theo công việc

Agent hiện tại sẽ được bổ sung khả năng sử dụng các cấu hình khác nhau tùy theo task và model.

```text
User Task
    │
    ├── Professional → Professional Harness
    ├── Legal        → Legal Harness
    ├── Office       → Office Harness
    ├── Web          → Web Harness
    └── Code         → Coding Harness
```

Mỗi harness gồm:

- System prompt.
- Guardrails.
- Skills.
- Tool guidance.
- Experience.
- Workflow.
- Context budget.
- Verification rules.

**Lợi ích:** model nhỏ chỉ tiếp nhận những hướng dẫn phù hợp với công việc hiện tại.

---

### ② Model Optimization — Tối ưu từ model nhỏ đến model frontier

#### Model nhỏ và model chạy local

Tùy chỉnh chiến lược thực thi theo khả năng của từng model.

Ví dụ cấu hình thử nghiệm:

| Configuration | Model 4B | Model 8B | Model 14B |
|---|---:|---:|---:|
| Active tools | 5 | 10 | 20 |
| Active skills | 1 | 2 | 3 |
| Experience | 1 | 2 | 4 |
| Subagents | 0 | 1 | 2 |
| Repair attempts | 1 | 1 | 1 |
| Prompt complexity | Thấp | Trung bình | Cao |

Đây là ví dụ cho các thử nghiệm sau này. Bản đầu chỉ nạp tối đa một workflow và một kinh nghiệm phù hợp, tắt delegation mặc định và giới hạn một lượt sửa. Mọi thay đổi cần được đo trên đúng model và hạ tầng đích.

**Lợi ích:** giảm context overload, sai tool calling và chi phí inference.

---

#### Model frontier — GPT, Claude, GLM và DeepSeek

Theo **D-6**, cùng một Rust Agent có thể kết nối với nhiều model qua gateway của doanh nghiệp. Mỗi model được đánh giá riêng cho ba vai trò.

| Vai trò | Nhiệm vụ | Ví dụ |
|---|---|---|
| Solver · Model thực thi chính | Hiểu yêu cầu, chọn tool, xử lý tài liệu và tạo sản phẩm | Claude trực tiếp sửa code hoặc GPT trực tiếp lập báo cáo |
| Editor · Model cải tiến harness | Đề xuất cách sửa workflow trên dữ liệu thử nghiệm được duyệt | GLM đề xuất thêm bước đối chiếu số liệu |
| Judge · Model đánh giá | Đánh giá độc lập theo tiêu chí đã đăng ký | DeepSeek đánh giá một báo cáo trên tập kiểm thử được phép |

Các ví dụ chỉ minh họa cách phân vai. Không gắn cố định một hãng với một vai trò. Mỗi vai trò có quyền, dữ liệu đầu vào, phiên bản và ngân sách riêng.

| Nhóm model | Khả năng cần kiểm chứng trước khi bật |
|---|---|
| Local / private, mọi kích thước | Context thực tế, bộ nhớ, tokenizer, định dạng hội thoại và gọi tool |
| OpenAI GPT | Chat Completions hoặc adapter Responses đã kiểm chứng, streaming, mã tool call và tính phí |
| Anthropic Claude | Chuyển đổi Messages, thứ tự tool_use và tool_result, giới hạn đầu ra và cache |
| Z.ai GLM | Endpoint, schema tool, đối số truyền theo luồng và khả năng tiếp tục sau khi gọi tool |
| DeepSeek | Chế độ suy luận, giới hạn tham số, tiếp tục hội thoại sau khi gọi tool và đo mức sử dụng |

```mermaid
flowchart LR
    A[Rust Agent trong sandbox] --> B[Proxy của doanh nghiệp]
    B --> C{Tuyến đã duyệt}
    C --> L[Local hoặc private]
    C --> G[OpenAI GPT]
    C --> H[Anthropic Claude]
    C --> Z[Z.ai GLM]
    C --> D[DeepSeek]
```

Mỗi lần chạy dùng **một tuyến đã chọn**. [Provider hiện tại của Rust](../../rust-lightweight-agent/src/provider.rs) hỗ trợ hai giao thức OpenAI Chat Completions và Anthropic Messages. Với sandbox ACHL, client gọi proxy Chat Completions của backend. Gateway giữ khóa API và chịu trách nhiệm chuyển đổi giao thức khi cần. Phải xác minh adapter có bảo toàn đầy đủ các tính năng mà task yêu cầu.

**Ví dụ thực tế.** Hai người cùng yêu cầu xử lý Excel. Người thứ nhất có dữ liệu chỉ được xử lý nội bộ nên chạy model local. Người thứ hai có dữ liệu được phép gửi tới một endpoint GPT đã duyệt nên có thể chọn GPT làm solver chính. Cả hai đều phải vượt kiểm tra worksheet và tổng doanh thu. Khi máy local quá tải, hệ thống báo rõ lý do và không tự chuyển file lên cloud.

### ③ Intelligent Tool Selection — Lựa chọn công cụ

Tận dụng `ToolRegistry`, `tool_search` và `--defer-tools` đã có trong Rust Agent.

Ví dụ với 100 công cụ:

```text
100 Available Tools
        │
        ▼
Task & Capability Selection
        │
        ├── 6 Active Tools
        ├── 20 Deferred Tools
        └── 74 Unavailable Tools
```

Agent chỉ được cung cấp những công cụ cần thiết và được phép sử dụng.

**Lợi ích:** giảm token cho tool definitions, giảm lựa chọn sai công cụ và kiểm soát quyền tốt hơn.

---

### ④ Adaptive Context Management — Quản lý context thông minh

Nâng cấp cơ chế context hiện tại.

- Phân bổ token budget theo task.
- Dành trước token cho kết quả.
- Giữ lại yêu cầu bắt buộc.
- Compact lịch sử khi cần.
- Loại bỏ tool schema không cần thiết.
- Truy xuất bằng chứng theo nhu cầu.
- Ước lượng token phù hợp với model và ngôn ngữ.
- Xử lý context overflow có giới hạn.

**Lợi ích:** model context nhỏ vẫn có thể xử lý công việc nhiều bước và tài liệu lớn.

---

### ⑤ Deterministic Tools — Giảm phụ thuộc vào suy luận của LLM

Chuyển các công việc có thể kiểm chứng bằng thuật toán cho công cụ chuyên dụng.

| Công việc | Công cụ |
|---|---|
| Tính toán | Calculation engine |
| Phân tích Excel | Spreadsheet tools |
| Tạo Word | Document generator |
| Xử lý PDF | PDF parser |
| Kiểm tra citation | Citation verifier |
| Kiểm tra code | Compiler và test runner |
| Kiểm tra website | Browser automation |
| Kiểm tra JSON | Schema validator |

**Lợi ích:** model nhỏ giảm gánh nặng tính toán. Model frontier cũng có thể đối chiếu kết quả bằng công cụ độc lập trước khi tạo báo cáo.

---

### ⑥ Automatic Verification & Repair — Tự kiểm tra và sửa lỗi

Đây là cải tiến quan trọng nhất đối với chất lượng runtime.

```mermaid
flowchart TD
    A[User Task] --> B[Agent Execution]
    B --> C[Generate Deliverables]
    C --> D[Independent Verification]

    D -->|Pass| E[Complete]
    D -->|Fail| F[Identify Errors]

    F --> G{Remaining Budget}

    G -->|Yes| H[Targeted Repair]
    H --> D

    G -->|No| I[Report Incomplete]
```

Agent sẽ kiểm tra:

- File đã được tạo chưa.
- File có mở được không.
- Công thức có lỗi không.
- Citation có tồn tại không.
- Code có compile không.
- Test có pass không.
- Website có hoạt động không.
- Đã đáp ứng đủ yêu cầu chưa.

Giai đoạn đầu cho phép một lần sửa lỗi có kiểm soát, giữ lại snapshot ban đầu.

**Lợi ích:** giảm tình trạng agent báo hoàn thành nhưng kết quả thực tế không sử dụng được.

---

### ⑦ Centralized Experience Memory — Bộ nhớ kinh nghiệm tập trung

Đây là phần kế thừa và mở rộng Experience Library của Harness².

```mermaid
flowchart TB
    S1[Sandbox 1] --> C[Centralized Learning]
    S2[Sandbox 2] --> C
    S3[Sandbox 3] --> C
    SN[Sandbox N] --> C

    C --> E[(Verified Experience)]
    C --> SK[(Improved Skills)]
    C --> W[(Optimized Workflows)]

    E --> H[Future Harness]
    SK --> H
    W --> H

    H --> NS[New Sandbox]
```

Sandbox được tạo và hủy sau mỗi lần chạy.

Kinh nghiệm được lưu tập trung tại hệ thống agentic, phân quyền theo:

- Tenant.
- Workspace.
- Project.
- Domain.
- Model.
- Workflow.
- Ngôn ngữ.

Theo phương án A đã chốt, hệ thống chỉ học từ số liệu, mã lỗi và kết quả kiểm tra được phép. Không sử dụng nội dung công việc riêng tư của user làm dữ liệu học.

**Lợi ích:** những lần chạy sau có thể hưởng lợi từ các cải tiến được phát hiện qua nhiều sandbox.

---

### ⑧ Recursive Harness Optimization — Tự cải thiện theo Harness²

Kế thừa thuật toán cốt lõi của Google Research.

```mermaid
flowchart LR
    A[Base Harness] --> B[Propose]
    B --> C[Probe]
    C --> D[Compose]
    D --> E[Evaluate]
    E --> F[Reflect]
    F --> G[Improved Harness]
    G --> A
```

| Bước | Công việc |
|---|---|
| Propose | Đề xuất cải tiến prompt, skill, workflow |
| Probe | Chạy thử trên sandbox độc lập |
| Compose | Tổng hợp những thay đổi có hiệu quả |
| Evaluate | So sánh với phiên bản hiện tại |
| Reflect | Tổng hợp kinh nghiệm đã được xác minh |
| Promote | Phát hành phiên bản tốt hơn |

#### Điểm cải tiến so với Harness²

Harness² cần `4k` lượt thực thi cho mỗi task trong một chế độ recursion.

Rust Agent sẽ tách quá trình sử dụng và quá trình tối ưu.

| Chế độ | Chi phí thực thi dự kiến |
|---|---|
| Production thông thường | 1 lần |
| Production cần repair | Tối đa 1 lượt sửa bổ sung |
| Offline optimization | 4k rollout theo Harness² |

**Lợi ích:** tận dụng khả năng tự cải thiện của Harness² mà không bắt mọi người dùng chịu chi phí recursion.

---

### ⑨ Automatic Continuous Learning — Tự học liên tục

Hệ thống tự động:

1. Thu thập số liệu từ sandbox.
2. Phát hiện lỗi lặp lại.
3. Gom nhóm các lỗi tương tự.
4. Tái hiện bằng dữ liệu mô phỏng hoặc benchmark.
5. Phân tích nguyên nhân.
6. Đề xuất harness mới.
7. Benchmark độc lập.
8. Phát hành cải tiến ít rủi ro.
9. Theo dõi hiệu quả.
10. Rollback nếu chất lượng giảm.

Có thể sử dụng model mạnh hơn để cải thiện harness cho model nhỏ.

```mermaid
flowchart TD
    A[Solver local hoặc frontier] --> B[Execution Metrics]
    B --> C[Failure Analysis]
    C --> D[Approved Synthetic Tasks]
    D --> E[Stronger Teacher Model]
    E --> F[Improved Skills and Workflows]
    F --> G[Evaluate With Target Solver]
    G --> H[Verified Harness]
    H --> A
```

**Lợi ích:** chuyển kinh nghiệm từ thử nghiệm thành workflow, skill và hướng dẫn dùng lại được mà chưa cần fine-tuning. Cơ chế này cũng áp dụng khi model đích là frontier.

Ví dụ, khi dùng GPT để đề xuất workflow cho Claude, hệ thống phải chạy cả bản cũ và bản mới trên cùng phiên bản Claude, cùng quyền tool và cùng ngân sách. Nếu muốn dùng workflow đó cho GLM, DeepSeek hoặc model local, hệ thống phải đánh giá lại ở từng đích.

---

### ⑩ Enterprise Evaluation & Deployment

Bổ sung cơ chế kiểm soát chất lượng trước khi phát hành.

| Level | Đánh giá |
|---|---|
| L0 | Security & Integrity |
| L1 | Deterministic Tests |
| L2 | Enterprise Internal Benchmark |
| L3 | External Official Benchmark |
| L4 | Production Canary |

Theo quyết định **D-5** bạn vừa chốt:

- Cho phép internal benchmark độc lập khi official benchmark không khả dụng và chính sách cho phép.
- Không được dùng internal benchmark để bỏ qua official benchmark đã thất bại.
- Tự động phát hành các thay đổi ít rủi ro.
- Thay đổi nhạy cảm cần human review.
- Canary deployment theo từng giai đoạn.
- Automatic rollback khi phát hiện regression.

---

#### Kiểm thử theo model và nghiệp vụ

Kế hoạch bắt đầu với **5 nhóm tuyến × 5 nhóm công việc = 25 tổ hợp tối thiểu**. Mỗi phiên bản, adapter hoặc ngôn ngữ bổ sung có thể làm tăng số trường hợp cần kiểm tra.

| Nhóm công việc | Benchmark tham chiếu | Sản phẩm cần kiểm tra |
|---|---|---|
| Professional | JobBench | Báo cáo đủ file, số liệu có thể đối chiếu |
| Legal | LAB | Trích dẫn đúng nguồn, đánh giá riêng lập luận pháp lý |
| Office | WorkBuddy Office | Workbook mở được, đủ worksheet nguồn, không cộng trùng |
| Web | WorkBuddy Web | Trang chạy được, thao tác trên trình duyệt hoạt động |
| Code | WorkBuddy Code | Bản vá đúng phạm vi, qua test và không gây lỗi cũ |

Mỗi tổ hợp được ghi nhận là **giả lập, bị chặn, thất bại hoặc đạt trên tuyến thật**. So sánh chất lượng, độ phủ chấm điểm, thời gian tới token đầu tiên, độ trễ p95, số token và chi phí cho mỗi task. Với local, đo thêm RAM và VRAM khi có thể. Với API đóng, ghi rõ chỉ số phần cứng không quan sát được và không tính phí trùng token cache hay reasoning. Thiếu dữ liệu tính phí thì tạm dừng phát hành.

D-5 chỉ cho phép thay thế bằng chứng benchmark trong phạm vi đã duyệt. Mọi tuyến vẫn phải đáp ứng D-6 về quyền sử dụng dữ liệu và tính tương thích. Chỉ thay đổi ít rủi ro R0/R1 mới đủ điều kiện tự động tăng lưu lượng theo các bước 5% → 20% → 50% → 100%.

---

## 3. Kiến trúc cuối cùng

```mermaid
flowchart TB
    U[User] --> BE[Agentic Platform]

    BE --> HM[Harness Manager]

    HM --> MP[Model Profile]
    HM --> TP[Task Profile]
    HM --> HR[Harness Registry]
    HM --> EX[Verified Experience]

    MP --> HP[Harness Package]
    TP --> HP
    HR --> HP
    EX --> HP

    HP --> SB

    subgraph SB[Disposable Sandbox]
        RA[Rust Lightweight Agent]
        CT[Context Manager]
        TL[Tool Registry]
        SK[Domain Skills]
        REQ[Model Request]

        RA --> CT
        CT --> REQ
        TL --> RA
        SK --> RA
    end

    REQ --> GW[BE Model Gateway]
    GW --> SOL[Selected Local or Frontier Solver]
    SOL --> GW
    GW --> RA
    RA --> TL
    RA --> V[Artifact Verification]

    V -->|Pass| O[Final Result]
    V -->|Recoverable once| RP[Targeted Repair]
    RP --> RA
    V -->|Unresolved| INC[Incomplete]

    V --> MT[Execution Metrics]

    subgraph ACL[Automatic Continuous Harness Learning]
        FA[Failure Analysis]
        SR[Synthetic Reproduction]
        PE[Propose]
        PB[Probe]
        CO[Compose]
        EV[Evaluation]
        DP[Automatic Promotion]

        FA --> SR
        SR --> PE
        PE --> PB
        PB --> CO
        CO --> EV
        EV --> DP
    end

    MT --> FA
    DP --> HR
    DP --> EX
```

## 4. Phân chia trách nhiệm triển khai

| Rust Lightweight Agent | Agentic Platform |
|---|---|
| Load Harness Package | Harness Registry |
| Prompt assembly | Harness selection |
| Tool selection | Experience Library |
| Context management | Failure aggregation |
| Gửi yêu cầu model và xử lý streaming | Gateway, quyền truy cập và chi phí theo model |
| Nạp kinh nghiệm đã duyệt | Automatic reflection |
| Tool execution | Recursive optimization |
| Execution budget | Benchmark orchestration |
| Repair execution | Independent verification |
| Runtime events | Centralized telemetry |
| Cancellation | Promotion và rollback |

Rust Agent vẫn giữ được đặc tính **lightweight, native, stateless và dễ triển khai trong sandbox**.

## 5. Mục tiêu cuối cùng

| Mục tiêu | Phương pháp |
|---|---|
| Model frontier thực thi trực tiếp | Gateway đã duyệt và profile riêng cho GPT, Claude, GLM, DeepSeek |
| Model nhỏ xử lý task phức tạp | Skills + workflow + deterministic tools |
| Giảm token | Dynamic tools + adaptive context |
| Giảm hallucination | Evidence retrieval + verification |
| Giảm lỗi thực thi | Automatic repair |
| Tăng chất lượng theo thời gian | Centralized learning |
| Giảm chi phí inference | Offline harness optimization |
| Hỗ trợ nhiều model | Model-specific harness |
| Hỗ trợ nhiều nghiệp vụ | Domain-specific harness |
| Đáp ứng enterprise | Isolation, audit, evaluation, rollback |
| Không cần fine-tune liên tục | Harness-level learning |

---

## 6. Kế hoạch triển khai

| Nhóm task | Kết quả cần đạt |
|---|---|
| T1–T9, gồm **T3a** | Đo baseline, kiểm tra package, ghim model và quyền, tối ưu context, xác minh đầu ra và thu số liệu an toàn |
| T10, T11 và **T11a** | Chuẩn bị bộ test cho năm nhóm nghiệp vụ, kết nối Rust vào fork Harness² và đánh giá độc lập từng tuyến model |
| T12–T15 | Kiểm tra tích hợp backend, worker, hệ thống học tập trung, điều kiện phát hành và rollback |
| T16 | Kiểm thử hồi quy, đo thực tế, diễn tập khôi phục và ghi lại các giới hạn |

**Tóm lại, Rust giữ cho client gọn nhẹ, Harness² cung cấp phương pháp cải thiện cách agent giải quyết công việc, còn hệ thống ACHL kiểm chứng và phân phối cải tiến cho từng model.** Doanh nghiệp có thể chọn model local để kiểm soát dữ liệu hoặc chọn model frontier làm solver chính khi được phép. Hiệu quả của harness mới phải được chứng minh trên chính model sẽ chạy production.

### Tài liệu liên quan

- [Specification ACHL v1.2 — 28 ca nghiệm thu](2026-12-19-automatic-continuous-harness-learning-design.en.md)
- [Implementation Plan — 18 task](2026-12-19-lightweight-agent-achl-plan.md)
- [SDD thiết kế kỹ thuật — workspace Superpowers cục bộ](../../.superpowers/sdd/2026-12-19-lightweight-agent-achl-plan/SDD.md)
- [Phân tích và so sánh Harness² với Rust Agent](2026-12-19-harness2-comparison.en.md)

**Trạng thái hiện tại:** Đã có thiết kế và kế hoạch. Chưa triển khai các thay đổi này trong Rust Agent hoặc xác nhận kết nối thật với từng provider. Chưa có số liệu để xếp hạng các model hay khẳng định mức cải thiện về chất lượng, token và tốc độ.
