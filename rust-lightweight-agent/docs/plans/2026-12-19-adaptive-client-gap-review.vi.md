# Rust Lightweight Agent — Phần còn thiếu trước khi tích hợp hệ thống tự học

Rà soát tại `266ef36`, Harness² `6868817518876de8fd170c6a8354daca273b6191`. Các khoảng trống bên dưới được ghi nhận trước khi triển khai. Thiết kế mới theo SPEC-ACHL-001 v1.3, D-7. Giữ nguyên bằng chứng nghiệm thu lịch sử T1–T16.

## Mục tiêu và ranh giới

Chạy được năm nhóm nghiệp vụ với gói đã duyệt, kể cả khi chưa có dịch vụ học. Đổi gói có thể thay đổi cách làm việc mà không cần build lại Rust. Mỗi lần chạy mới dùng trạng thái sạch. Sửa lỗi trong cùng lần chạy giữ nguyên gói, quyền và ngân sách.

- **Đã chốt** theo [phân công §4](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-summary-report.vi.md#L458) và [SPEC-ACHL-001](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md) FR-RUN-05, FR-RST-01..08. Host xác thực template, chọn release và cấp quyền. Rust kiểm tra gói, dựng yêu cầu, thực thi, nhận phản hồi sửa lỗi và trả sự kiện. Worker kiểm tra độc lập.
- **Đã chốt D-7**. Dùng một binary Rust cho cả standalone và connected. Standalone tự chọn workflow theo catalog cục bộ. Connected chỉ thu hẹp tài nguyên của gói được BE cấp. Không cần dịch vụ hoặc process riêng để chọn harness.
- **Mốc nghiệm thu cục bộ** gồm C01–C13 bên dưới. C14 chuẩn bị cho thử nghiệm offline. Kết quả local không cấp nhãn verified cho production, không thay D-5/D-6.

## Trạng thái sau khi tích hợp vào client

Xem [đối chiếu R01–R17 và kết quả Qwen3 4B](2026-12-20-adaptive-harness2-comparison.vi.md) để biết trạng thái mới nhất. Các ghi chú bên dưới mô tả mốc trước khi thêm tool tài liệu, thử nghiệm recursion và chạy model thật.

- C05–C09 đã có [catalog](../../src/harnesses.json), [bộ chọn](../../src/adaptive.rs), điều chỉnh tool, lesson và context. Năm workflow là hướng dẫn nghiệp vụ. Chưa có bộ helper và gói ACHL production trọn vẹn cho cả năm nhóm.
- C01–C04, C10–C13 đã có kiểm tra bổ sung về gói, route, quyền, retry, file, định dạng, sự kiện và test CLI với provider giả lập. Sửa câu trả lời không bật tool. Sửa artifact trong connected vẫn cần checker và bridge độc lập. Chưa xác minh đủ ma trận nghiệp vụ bên dưới, model live hoặc staging.
- C14 và worker tự học vẫn nằm ngoài bản tích hợp này. Xem [cách chạy](../../README.md#adaptive-workflows-in-the-existing-binary).

## Danh sách triển khai theo phụ thuộc

Mỗi hàng mô tả phần còn phải làm hoặc chứng minh. M1–M14 là các ghi chú tồn đọng trong review T16, không phải 14 lỗi đã tái hiện. Ưu tiên và cách chia việc dưới đây là đề xuất.

### P0 — Bảo đảm mỗi lần chạy dùng đúng gói và đúng hạn mức

| ID | Hiện trạng và việc cần làm | Bằng chứng để đóng |
|---|---|---|
| C01 · Gói | [load_launch và trusted_named_sections](../../src/achl.rs) đã kiểm digest và schema. So khớp family của contract, assignment, manifest. Kiểm profile và ngôn ngữ đã khai báo cho mọi mục được nạp. Xử lý frontmatter đúng dòng phân cách. Chặn tên Windows mơ hồ, ADS, thư mục ngoài khai báo theo chính sách đóng. M2–4, M8, M10. | Gói hợp lệ chạy được. Đổi riêng family, reference, prompt, đường dẫn hoặc nội dung sau khi pin đều bị từ chối trước model. Không tự hạ xuống chế độ thường. |
| C02 · Cách ly | Đưa cấu hình cách ly từ [CLI](../../src/cli.rs#L1282) về nơi tạo harness để caller thư viện cũng được bảo vệ. Chặn steering, cấu hình người dùng, shell và đường dẫn phụ không cần thiết. Xác định rõ quyền web qua helper được duyệt. Dọn pending MCP khi abort, sửa chú thích refresh. M5–7, M9. | Test cả CLI và thư viện với cấu hình giả trong home, workspace và MCP refresh. Không phát sinh truy cập ngoài quyền, không còn tiến trình con sau hủy. |
| C03 · Model | [validate_profile](../../src/achl.rs#L1008) đã kiểm một phần route. Kiểm URL theo chính sách host độc lập, giao thức và grant. Với mỗi tham số, xác định Rust gửi, gateway quản lý hay từ chối. Không chấp nhận rồi bỏ qua. Đối chiếu metadata route có thể xác minh với host. M1. | Ghi nhận request thật tại proxy test. Kiểm local-only, sai endpoint, tham số không hỗ trợ, thiếu grant bắt buộc, không chuyển model. Dùng cùng task trên hai profile có ngân sách khác nhau. |
| C04 · Ngân sách | [Vòng gọi model](../../src/harness.rs#L3445) cần chung một bước kiểm deadline, hủy và giữ lượt cho cả lần gọi lại sau overflow. Đếm retry riêng, giữ giới hạn chung khi repair. Tách yêu cầu tool sai khỏi từ chối quyền, hết ngân sách, hủy và lỗi I/O. M12, M14. | Còn một lượt thì overflow chỉ gửi một request. Còn hai lượt thì tối đa hai request. Hết hạn giữa hai lần không gửi tiếp. Kiểm số liệu bằng số request proxy thực nhận. |

### P1 — Chạy nghiệp vụ khi chưa có dịch vụ học

| ID | Hiện trạng và việc cần làm | Bằng chứng để đóng |
|---|---|---|
| C05 · Bộ gói mẫu | [Fixtures](../../benchmarks/achl/fixtures.json) hiện mô tả kiểm tra sản phẩm. Tạo riêng năm gói baseline thực thi được, mỗi gói có template, nguồn được phép, loại và số lượng đầu ra, prompt, một workflow, tool bắt buộc/tùy chọn, checks và giới hạn. Dùng schema hiện có, ghi rõ ánh xạ ID giữa fixture và runtime. | Từng gói đi qua loader thật và được model test nhận đúng prompt, workflow, tools. Không đưa đáp án, test ẩn hay verdict vào gói. |
| C06 · Chọn nghiệp vụ cục bộ | Client nhận tùy chọn auto hoặc family cụ thể. Connected giữ template và digest do BE phê duyệt, có thể lọc reference và lesson theo adaptiveTriggers. | Cùng đầu vào và catalog cho cùng lựa chọn. Yêu cầu mơ hồ quay về hướng dẫn chung. User không thể thay gói connected bằng catalog cục bộ. |
| C07 · Workflow và kinh nghiệm | [Prompt assembly](../../src/achl.rs#L1107) hiện nhận đúng một skill và tối đa một lesson. Trigger mới kiểm có nội dung. Rust khớp điều kiện lesson theo template, phạm vi, profile và ngôn ngữ trước khi dựng prompt. Rust chỉ nạp mục hợp lệ. Quy định bước lấy bằng chứng, tạo đầu ra và xử lý thiếu nguồn cho từng workflow. | So sánh request khi có và không có lesson. Sai miền hoặc sai ngôn ngữ không lọt vào prompt. Chạy mới không kế thừa nội dung lần trước. Không tự ghi lesson. |
| C08 · Công cụ | Mở rộng [AchlToolPolicy](../../src/tools/mod.rs#L136) và registry hiện có. Tính giao giữa workflow, policy và khả năng đã cài. Kiểm helper thật cần cho từng gói qua builtin hoặc MCP, không viết lại toàn bộ Office, PDF, browser trong binary. Giữ tool bắt buộc khi thu gọn context. | Chứng minh tool tùy chọn được tìm và gọi qua tool_search, tool cấm không xuất hiện sau refresh. Thiếu helper bắt buộc trả unsupported_capability trước khi gọi model. |
| C09 · Context | [fit_achl_request](../../src/harness.rs#L3269) đã loại lesson, schema và cắt observation. Hiệu chỉnh tokenizer hoặc ước lượng theo profile và ngôn ngữ. Giữ source handle, phát hiện chưa xử lý, ràng buộc và cách đọc lại bằng chứng. Nối examples với nguồn thực hoặc bỏ nhánh không thể chạy. M11. | Dữ liệu dài EN/VI, bảng tính, mã nguồn. Sau compact vẫn truy xuất lại được chứng cứ và giữ check bắt buộc. Không đủ chỗ thì capacity_exceeded. |
| C10 · Kiểm tra và sửa | [RPC test](../../tests/achl_rpc.rs) đang dùng bridge và checker giả. Dùng host test quản lý snapshot bất biến và chạy checker độc lập. Làm rõ hoặc bỏ resolve_check_entrypoint chưa được gọi nếu do host sở hữu. Không chạy lệnh tùy ý từ package. M13. | A đạt thì dừng. A lỗi có thể sửa thì gửi đúng một follow-up, giữ A, kiểm lại mọi điều kiện trên B. B gây lỗi mới, scanner thiếu, timeout hoặc chưa terminal đều không đạt. Không lặp tác dụng phụ. |

### P2 — Sẵn sàng nối hệ thống tự học

| ID | Việc cần làm | Bằng chứng để đóng |
|---|---|---|
| C11 · Tiến trình | Host chuyển sự kiện từ [RPC](../../src/wss_stream.rs) thành các bước chọn gói, preflight, model delta, tool, artifact, check, repair và kết thúc. Tách xác nhận prompt khỏi terminal và verdict. Giữ RPC riêng tư, không bật ACHL trên cổng WSS công khai. | Một client test quan sát được tiến trình trước khi xong. Hủy khi model, tool hoặc repair đang chạy không sinh thành công muộn. Dữ liệu trả UI tách riêng khỏi dữ liệu học. |
| C12 · Số liệu | Tận dụng [AchlRunMetrics](../../src/harness.rs#L238). Kiểm định nghĩa và giới hạn từng bộ đếm, phân biệt thiếu dữ liệu với giá trị 0. Host mô phỏng phép chiếu FR-DAT-01. BE thật sẽ đối soát usage, chi phí, verdict và gắn scope. | Test cố tình đưa nội dung riêng tư vào lỗi, prompt, URL và tên file. Chỉ số và enum được phép qua biên học. Thiếu telemetry không làm mất sản phẩm. Không lưu raw transcript cho learner. |
| C13 · E2E không phụ thuộc learner | Chạy binary Rust thật qua run hoặc run --rpc → proxy scripted → tool thật → artifact → checker → repair → terminal. So baseline với workflow thay đổi. Khởi động lại bằng release mới rồi quay về bản cũ. | Chạy đủ ma trận dưới đây trong môi trường sạch với learner tắt. Lưu revision, digest trong bằng chứng test nội bộ, số request, kết quả và lý do skip. Không tính mock là model live. |
| C14 · Harness² offline | Khôi phục hoặc đóng gói adapter RustAgentSubstrate có thể dựng lại từ checkout sạch. [Sổ triển khai](achl-implement-state.md#L26) ghi fork 6a489e4, hiện chưa tìm thấy trong workspace. Dùng cùng binary và package cho baseline, probe và composed run. | Smoke Linux trên dữ liệu tổng hợp, k=1 rồi k=2 cả parallel và sequential khi có budget. Chặn điểm và rubric khỏi solver/editor. Tách kết quả smoke, benchmark chính thức và kiểm định nội bộ. |

## Năm bài kiểm tra tối thiểu

Mỗi dòng cần một ca đạt ngay, một ca sai có thể sửa và một ca không thể hoàn tất. Dùng [check ID đã có](../../benchmarks/achl/fixtures.json). Thêm ca chung cho thiếu quyền, model lỗi, hủy, quá hạn và gói bị sửa. Kết quả fixture chỉ chứng minh các thuộc tính được kiểm.

| Nhóm | Hành vi phải quan sát | Ca lỗi và điều kiện dừng |
|---|---|---|
| Professional | Tạo report.md và appendix.csv từ cùng nguồn, kiểm prof.artifacts và prof.totals | Tổng không khớp phải được phát hiện. Thiếu nguồn thì không tự bịa số. |
| Legal | Đọc nguồn được cấp, đối chiếu đoạn trích với điều khoản bằng legal.pinpoint | Đúng tài liệu nhưng sai điều khoản phải bị phát hiện. Không xác minh được thì báo thiếu bằng chứng. |
| Office | Dùng helper xử lý bảng, kiểm office.coverage và office.safety | Thiếu sheet hoặc công thức lỗi phải bị phát hiện. Nội dung không an toàn không được phát hành. |
| Web | Dùng trình duyệt cô lập, kiểm thay đổi trạng thái bằng web.action | Trang có sẵn dòng chữ đích nhưng nút không hoạt động phải trượt. Không tự lặp giao dịch chưa rõ kết quả. |
| Code | Chỉnh đúng phạm vi, chạy code.boundary và code.tests từ phía kiểm tra | Sửa test để lách hoặc ghi ngoài phạm vi phải trượt kể cả khi test báo xanh. |

## Phần kế thừa Harness² và phần dành cho giai đoạn sau

- [tree.py](../../../harness2/harness2/core/tree.py) cung cấp ý tưởng giới hạn bề mặt chỉnh sửa. Rust giữ manifest đóng, không nhập hook hoặc script do editor sinh.
- [selection.py](../../../harness2/harness2/core/selection.py) chọn giữa kết quả rollout. C06 là yêu cầu sản phẩm riêng. [context.py](../../../harness2/harness2/core/context.py) dựng chứng cứ cho quá trình cải tiến, khác ngân sách context của solver ở C09.
- [recursion.py](../../../harness2/harness2/core/recursion.py), [proposer.py](../../../harness2/harness2/core/proposer.py) và [library.py](../../../harness2/harness2/core/library.py) thuộc worker offline. C14 chuẩn bị khả năng gọi Rust lặp lại trong workspace riêng. Không chạy chu kỳ đề xuất, thử, tổng hợp và phản tư trên dữ liệu người dùng.
- Sau này platform sở hữu registry, scope, kho kinh nghiệm, học từ số liệu, ngân sách study, đối soát billing, đánh giá độc lập, canary và rollback. Chưa được tuyên bố đạt production cho đến khi có [bằng chứng staging, model và benchmark](achl-implement-state.md#L45).
