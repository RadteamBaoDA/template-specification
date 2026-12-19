# SDD — Cải thiện Rust Lightweight Agent cho sandbox dùng một lần

| Trường | Giá trị |
|---|---|
| Phiên bản | 1.1 · 19/12/2026 · thiết kế kỹ thuật, chưa triển khai |
| Phạm vi | Client Rust, bridge, hợp đồng kiểm thử và điểm bàn giao cho nền tảng |
| Yêu cầu chuẩn | [SPEC-ACHL-001 v1.2](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md) |
| Thực thi | [Kế hoạch tại workspace](plan.md) · [Tiến độ](progress.md) · [Bản gốc](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-achl-plan.md) |
| Căn cứ | [Đối chiếu Harness²](../../../specification/lightweight-agent/2026-12-19-harness2-comparison.en.md) · [Lịch sử quyết định](../../../specification/lightweight-agent/2026-12-19-harness2-achl-conversation.md) |

## 1. Kết quả cần đạt

Với từng model đã chọn và cùng ngân sách, đo xem agent có tạo ra nhiều sản phẩm đạt kiểm tra hơn hay không. Cải tiến chỉ được phân phối trong phạm vi đã chứng minh hiệu quả. Không thêm Python, cơ sở dữ liệu học tập hay dịch vụ lắng nghe vào binary Rust. Người dùng chạy client thông thường vẫn có hành vi hiện tại.

Ba lựa chọn đã được cân nhắc. Chạy toàn bộ Harness² trong mỗi sandbox cần 4k lần thực thi cho một chế độ. Lưu thư viện kinh nghiệm cục bộ mất tác dụng sau khi hủy sandbox. Phương án được chọn giữ vòng lặp Rust và chuyển việc tái hiện, so sánh, học và phát hành ra worker riêng. Production chỉ cung cấp số đo và mã lỗi được phép.

## 2. Ranh giới triển khai

```mermaid
flowchart LR
    BE[BE xác thực và ghim phiên bản] --> BR[Bridge độc quyền stdin]
    BR --> R[Rust run --rpc]
    R --> T[Tool và MCP được phép]
    R --> A[Snapshot đầu ra]
    A --> V[Checker cô lập]
    V -->|Một lượt sửa nếu còn ngân sách| BR
    V --> U[Kết quả có kiểm soát quyền]
    V --> P[BE chọn trường số và mã lỗi]
    P --> L[Worker tái hiện trên fixture]
    L --> Q[Đánh giá độc lập D-5]
    Q -->|Phiên bản mới cho lần sau| BE
```

| Chủ sở hữu | Quyết định | Điều không được làm |
|---|---|---|
| BE | Xác thực, chọn template, quyền, ngân sách, ghim phiên bản, kiểm tra lease | Tin vào quyền hay trạng thái thành công do model tự khai |
| Bridge | Khởi chạy tiến trình, đối chiếu ID, chuyển các lệnh giới hạn, nhận artifact | Chuyển RPC tùy ý từ FE hoặc dùng seq nội bộ để ACK bridge |
| Rust | Ghép prompt đã duyệt, chọn tool, giữ giới hạn cục bộ, phát event | Tự tăng quyền, đổi model, lưu kinh nghiệm dùng chung hoặc tự công bố verified |
| Checker | Kiểm tra đúng phiên bản đầu ra trong môi trường sạch | Gửi rubric ẩn cho solver hay thực thi macro tài liệu |
| Worker đánh giá | Tái hiện lỗi, thử thay đổi, quyết định dựa trên tập độc lập | Tái sử dụng prompt, source, đường dẫn, embedding hoặc log thô của user |

## 3. Thay đổi trong Rust

Các tên bổ sung dưới đây là đề xuất kỹ thuật. Tất cả đường dẫn source tính từ [rust-lightweight-agent](../../../rust-lightweight-agent/) tại fa77ce7.

| Điểm vào | Điều chỉnh và bất biến | Bằng chứng |
|---|---|---|
| src/cli.rs · parse_run, execute | Chấp nhận cặp cờ --achl-assignment và --achl-package chỉ khi run --rpc. Kiểm tra trước khi tạo provider. | T2–T3 |
| src/achl.rs · mô-đun mới | Đọc assignment tin cậy và package chỉ đọc. Đối chiếu digest, giới hạn, nguồn, profile, expiry và nội dung catalog. Giữ byte đã kiểm tra trong bộ nhớ. | T2 |
| src/harness.rs · HarnessConfig, Harness::new | Cấu hình ACHL tùy chọn, mặc định None. Workspace không tin cậy, không tự nạp hook, session hoặc MCP ngoài catalog. | T3–T4 |
| src/agent/prompt.rs · build_system_prompt_sections | Giữ nguyên yêu cầu, điều kiện hoàn tất, công cụ thiết yếu. Tối đa một workflow và một lesson phù hợp. | T4 |
| src/tools/mod.rs · sync_mcp_tools, activate_tools | Kiểm soát quyền khi đăng ký, tìm kiếm, kích hoạt và ngay trước lời gọi. Tên giống nhau nhưng schema thay đổi phải kiểm tra lại. | T5 |
| src/harness.rs · prepare_next_turn, stream | Tính ngân sách ở request cuối sau khi đổi tool. Giữ phần bắt buộc khi compact. | T6 |
| src/agent/tools.rs và src/harness.rs | Giữ chỗ trước khi spawn song song. Tính cả retry và repair. Không cho Stop hook tự tạo thêm vòng sửa. | T7 |
| src/cli.rs · run_stdin_rpc và src/wss_stream.rs | Dùng lại RpcCommand và vòng xử lý hiện có. Chặn lệnh ngoài danh sách trước khi đưa vào queue. | T3, T8–T9 |

### 3.1. Hợp đồng khởi chạy

```rust
// Proposed signatures, not production code
pub fn load_launch(
    assignment: &std::path::Path,
    package: &std::path::Path,
) -> Result<VerifiedLaunch, LaunchError>;

pub fn trusted_sections(
    launch: &VerifiedLaunch,
) -> Result<Vec<String>, LaunchError>;
```

Assignment do host đặt ngoài vùng ghi của agent. Manifest schema 1 theo §4 của spec. Kiểm tra cả liên kết gián tiếp của skill. Không lấy digest kỳ vọng từ file đang được kiểm tra. Package bị thay thế phải bị cách ly. Chỉ BE được chọn baseline đã phê duyệt. Nếu không có baseline hợp lệ, dừng trước inference.

Rust chỉ nhận prompt, get_state, get_context_breakdown và abort. Mỗi lúc có một prompt đang chạy. Bridge gắn ID riêng cho lần sửa. Dùng EOF sau khi có kết quả cuối. Cấm tải session và đổi quyền qua RPC. src/wire.rs::Init của Code Wiki vẫn giữ nguyên.

### 3.2. Context và công cụ theo từng model

1. BE ghim provider, model, revision, tuyến, khu vực, adapter và giới hạn. Với model local, ghi cả quantization, tokenizer và template. Với API đóng, ghi rõ trường do provider quản lý.
2. Lấy giao của tool được template cho phép, quyền hiện hành và khả năng cài đặt. Thiếu helper bắt buộc thì báo unsupported_capability.
3. Hiện tool bắt buộc ngay. Đưa tool tùy chọn vào danh sách --defer-tools cụ thể. Khi mở thêm tool, tính lại toàn bộ token.
4. Ngân sách đầu vào bằng context trừ phần dành cho output, observation và biên an toàn. Nếu thiếu, bỏ lesson tùy chọn, ví dụ, schema chưa dùng rồi rút gọn observation cũ.
5. Sau một lần xử lý overflow mà vẫn không vừa, trả capacity_exceeded. Không âm thầm cắt yêu cầu, quyền hoặc vị trí nguồn.
6. Đo đối chứng ba cấu hình mặc định, giới hạn tool, giới hạn kèm defer. Ghi cả tỷ lệ bỏ sót tool. Chỉ tăng độ phức tạp nếu cấu hình đơn giản chưa đủ tốt.

### 3.3. Solver chính từ local đến frontier

Theo D-6, agent có thể dùng model local, OpenAI GPT, Anthropic Claude, Z.ai GLM hoặc DeepSeek để trực tiếp giải quyết từng task. Vai trò solver độc lập với editor và judge. Chỉ bật tuyến sau khi xác nhận quyền, vùng dữ liệu, chi phí và khả năng gọi tool của đúng phiên bản.

- T3a ghim profile trước inference. Rust dùng endpoint Chat Completions của BE. BE giữ khóa API và kiểm chứng chuyển đổi giao thức nếu cần. Không tự chuyển từ local sang cloud khi gặp lỗi.
- T11a đối chiếu tối thiểu 25 cặp tuyến và nhóm task, tách mock, bị chặn, thất bại và đủ bằng chứng chạy thật. Mỗi cặp so sánh baseline và candidate trên cùng solver.
- D-5 không cho phép bỏ qua kiểm tra quyền và tương thích. Thay đổi adapter, model hoặc phiên bản phải đánh giá lại. Không ghi dữ liệu suy luận riêng tư vào learning.

## 4. Vòng đời và xử lý lỗi

```mermaid
stateDiagram-v2
    [*] --> Bound
    Bound --> Running
    Running --> Checking
    Checking --> Repairing: lỗi có thể sửa và còn hạn mức
    Repairing --> Rechecking
    Rechecking --> Recorded
    Checking --> Recorded: đạt hoặc không thể sửa
    Running --> Fenced: hủy hoặc hết hạn
    Checking --> Fenced: mất lease
    Repairing --> Fenced: hủy hoặc mất lease
    Rechecking --> Fenced: mất lease
    Recorded --> Deleted
    Fenced --> Deleted
```

- ACK chỉ cho biết lệnh đã được tiếp nhận. agent_end vẫn phải được đối chiếu với trạng thái dừng, lỗi provider và phiên bản snapshot.
- Checker kiểm tra đầy đủ điều kiện công khai trên bản bất biến. Lượt sửa làm việc trên bản sao. Không đạt bất kỳ điều kiện bắt buộc nào thì trả incomplete. Không ghi đè bản gốc.
- Hủy, mất quyền hoặc TTL hết hạn khiến BE chặn ghi muộn trước khi xóa. Không chờ upload cuối nếu admin kill. Chỉ giải phóng chỗ sau khi xác nhận đã xóa.
- Receipt và outbox cùng transaction. Redelivery không nhân đôi thống kê. Nếu thiếu dữ liệu quan sát thì chặn tăng lưu lượng. Không đợi worker học để trả kết quả cho user.

## 5. Ví dụ xuyên suốt Office

Nhiều sandbox cùng phạm vi báo OFFICE_COVERAGE. Sau khi đạt ngưỡng §6, worker dùng workbook tổng hợp chứa sheet hoàn tiền bị ẩn và sheet tổng hợp. Không lấy workbook thật. Baseline bỏ sót hoàn tiền. Candidate đọc tất cả sheet lại cộng trùng phần tổng hợp. Checker phải phát hiện cả hai lỗi. Candidate cuối chỉ được chọn nếu đối chiếu chính xác từng nguồn một lần và qua holdout chưa dùng để sửa.

Thử nghiệm tương ứng ở các nhóm khác gồm thiếu file đính kèm nghề nghiệp, trích dẫn pháp lý sai vị trí, nút web không hoạt động và patch không qua test công khai. Thiếu trình duyệt hoặc renderer dẫn đến unavailable. Không tự ghi thành công.

## 6. Quyết định phát hành D-5

| Trạng thái | Hành động |
|---|---|
| Kiểm tra nội bộ hoặc chính thức thất bại | Từ chối, không dùng sự cố sau đó để xóa kết quả |
| Bị chặn do bản quyền, hạ tầng đã thử lại đủ hoặc không hỗ trợ nghiệp vụ | Chỉ dùng holdout nội bộ được duyệt từ trước, đúng phạm vi và không có điều khoản bắt buộc kết quả chính thức |
| Thiếu điểm, bỏ chạy do phí hoặc không rõ nguyên nhân | Giữ bản hiện tại nếu bằng chứng bắt buộc |
| R0/R1 đạt đủ các cổng | Canary 5%, 20%, 50%, 100% theo FR-REL-03 |
| R2 | Duyệt chuyên môn trước canary |
| R3 | Quy trình phát hành phần mềm và bảo mật riêng |

Kết quả internal_only không phải điểm chính thức. Nếu xác nhận thất bại chính thức sau canary, dừng phiên bản tương ứng và quay về bản hợp lệ. Thành công ở một workflow hoặc ngôn ngữ không cho phép triển khai ở phạm vi khác.

## 7. Cách bàn giao

Đọc plan.md và progress.md trước mỗi đợt. T1–T9 chạy tại client. T10–T11a cần fixture và fork thí nghiệm riêng. T12–T15 cần mapping thật của repo sản phẩm trước khi sửa BE hoặc worker. T16 đối chiếu bằng chứng và tập dượt rollback. Dừng ở trạng thái blocked nếu thiếu quyền, môi trường hoặc dữ liệu bắt buộc. Không đánh dấu verified-staging dựa vào mock.
