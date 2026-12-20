# Đối chiếu Rust Lightweight Agent với yêu cầu nghiệp vụ và Harness²

Đánh giá checkout tại 3beae1f cộng thay đổi đang làm việc. Đối chiếu [10 cải tiến](../../../specification/lightweight-agent/2026-12-19-lightweight-agent-summary-report.vi.md), [SPEC-ACHL-001, D-7](../../../specification/lightweight-agent/2026-12-19-automatic-continuous-harness-learning-design.en.md), [các khoảng trống ban đầu](2026-12-19-adaptive-client-gap-review.vi.md) và [Harness² tại 6868817](https://github.com/google-research/harness2/tree/6868817518876de8fd170c6a8354daca273b6191/harness2/core).

**Kết luận** — Có thể thử E2E cục bộ. Chưa đủ điều kiện công bố tương đương Harness² hoặc nghiệm thu production. Một binary Rust tự chọn workflow ở standalone. Trong connected, BE quyết định release và quyền. Bộ chạy Python chỉ phục vụ nghiên cứu offline.

## Kết quả ngày 20/12/2026

Chromium chạy qua Express, OpenSandbox, Rust WSS và proxy trên Docker Desktop. Với [Qwen3 4B](../../../sample-code/tests/model-cases.ts), 5/5 bài qua, 9 request theo metrics của Rust. Với provider giả lập, 14/14 qua, 26 request. Dọn sạch 18/18 phiên, không còn sandbox mang nhãn hai lượt. Xem `sample-code/reports/e2e-2026-12-20T05-20-56-591Z/summary.json` và `e2e-2026-12-20T05-21-46-796Z/summary.json`. Lần chạy này tách bridge và cổng server 18080 vì một stack khác đang giữ 8080. Dải cổng sandbox 40000–48999 tránh các cổng Windows dành riêng đã làm hỏng lần chạy trước.

Rust qua 517 test, bỏ qua pilot staging. Test hủy interaction qua thêm 10 lần. Node qua 201, React qua 17, E2E giả lập qua 9, typecheck và build web thành công. Ba test Python kiểm tra selector qua. Bản sửa giữ dấu khi tính, xét sheet ẩn và chỉ kiểm tra trực tiếp một tập nhỏ biểu thức số nguyên có một tham số. Rust không thực thi Python từ dữ liệu.

### 30 seed với Qwen3 4B

| Báo cáo | Baseline | Adaptive | Token baseline | Token adaptive |
|---|---:|---:|---:|---:|
| [1001–1010](../../benchmarks/adaptive/results/acceptance/quality-1001.json) | 23/50 | 50/50 | 76.826 | 136.336 |
| [2001–2010](../../benchmarks/adaptive/results/acceptance/quality-2001.json) | 21/50 | 50/50 | 75.851 | 136.385 |
| [3001–3010](../../benchmarks/adaptive/results/acceptance/quality-3001.json) | 25/50 | 50/50 | 76.815 | 136.341 |
| Tổng | 69/150 | 150/150 | 229.492 | 409.062 |

Đúng route 150/150. Adaptive tốn thêm khoảng 78% token. Chỉ thay số trên năm mẫu, trong đó nhóm 3001–3010 được chạy lần đầu sau bản sửa cuối. Chỉ adaptive bật hợp đồng JSON và kiểm tra số học. Không thể quy toàn bộ chênh lệch cho routing hay ngoại suy ra công việc thực tế.

Ở seed 1011, workflow do selector chọn ban đầu chỉ đạt 4/5 ở cả [parallel](../../benchmarks/adaptive/results/acceptance/gated-parallel-k2.json) và [sequential](../../benchmarks/adaptive/results/acceptance/gated-sequential-k2.json). Bài Professional sai tổng âm. Bản mới kiểm tra ứng viên trên dữ liệu phát triển 1012 và so với bản gốc trên 1013 khi có ứng viên hợp lệ. Chỉ thay khi đúng hơn hoặc cùng đúng và ít token hơn. Không dùng điểm 1011 để quyết định. Cả [parallel](../../benchmarks/adaptive/results/acceptance/validated-parallel-k2.json) và [sequential](../../benchmarks/adaptive/results/acceptance/validated-sequential-k2.json) đều giữ bản gốc cho 5 nhóm và đạt 5/5. Lệnh trả mã 1 do baseline có bài sai. Chưa chứng minh lợi ích của composition. Provider giả lập qua 40/40 probe mỗi mode.

### Một bài Harvey LAB

Harness² chọn đúng `antitrust-competition/analyze-antitrust-hsr-strategy` khi dry-run với k=1 parallel. [Adapter](../../benchmarks/adaptive/lab_smoke.py) đọc 9 tài liệu tại Harvey b58a28ae9fde5ee4b810e53b4fd0a1915325a35d, gửi 14 phần cho Rust và yêu cầu viết 4 mục. Hai lần truyền cả văn bản qua đối số tool bị cắt nên Python đóng gói DOCX. Bản nháp 1.003 từ nhắc tên 6 nguồn. Có lỗi coi 27,3% là vượt 30%, bỏ sót email bất lợi và cơ sở pháp lý. Không dùng làm tư vấn.

[Bộ chấm local](../../benchmarks/adaptive/lab_judge.py) chỉ đưa DOCX đã đối chiếu SHA-256 vào thư mục output, dùng prompt và score_rubric của Harvey. Qwen3 4B vừa viết vừa chấm, đạt 37/50 tiêu chí, điểm toàn bài 0/1. Xem `sample-code/reports/lab-20261220-121123/`. Đây là chẩn đoán có thiên lệch tự chấm. Chưa có điểm Harness² chính thức.

Chạy lại tại gốc workspace bằng Docker Desktop với volume đã chuẩn bị từ Harness² 6868817, Harvey cùng revision, venv của Harvey, pandoc và LM Studio. Dùng thư mục mới cho từng lượt. Không chuyển rubric cho solver.

```powershell
$report = New-Item -ItemType Directory -Path "sample-code/reports/lab-$(Get-Date -Format yyyyMMdd-HHmmss)"
$scripts = (Resolve-Path rust-lightweight-agent/benchmarks/adaptive).Path
$lab = '/workspace/dependencies/harvey-labs'
docker run --rm --cap-drop ALL --security-opt no-new-privileges --mount 'type=volume,source=agent-sample-harness2-6868817,target=/task,volume-subpath=dependencies/harvey-labs/tasks/antitrust-competition/analyze-antitrust-hsr-strategy,readonly' -v "$($report.FullName):/report" -v "${scripts}/lab_smoke.py:/lab.py:ro" --entrypoint python3 agent-sample-bench:quality -B /lab.py
if ($LASTEXITCODE) { throw 'LAB solver failed' }
docker run --rm --cap-drop ALL --security-opt no-new-privileges -v agent-sample-harness2-6868817:/workspace:ro -v "$($report.FullName):/report" -v "${scripts}/lab_judge.py:/judge.py:ro" -w $lab --entrypoint "$lab/.venv/bin/python" agent-sample-bench:local -B /judge.py
```

Kiểm tra upstream còn thiếu HARNESS2_SOLVER_MODEL và dependencies OpenCode do Bun hết thời gian tải. Chưa cấu hình judge độc lập. CLI upstream hỗ trợ oc/cx, Rust dùng adapter riêng. Chưa chạy JobBench và WorkBuddy. Pilot cần BE staging, token, workspace và image digest.

## Lịch sử trước bản sửa cuối

Lần chạy OpenSandbox thật trên Docker Desktop qua 14/14 test Chromium. Express khởi động Rust WSS với catalog tích hợp và quyền ask bị khóa. Mỗi nhóm có một bài kiểm tra riêng qua proxy và provider giả lập. Xem [dữ liệu và điều kiện kiểm tra](../../../sample-code/tests/adaptive-cases.ts) và [Playwright](../../../sample-code/web/e2e/adaptive.spec.ts). Có 26 request tới provider, 13 phiên độc lập, 13 lần dọn dẹp thành công và 0 sandbox còn lại. Báo cáo local nằm tại `sample-code/reports/e2e-2026-12-19T19-26-16-313Z/summary.json` trong thư mục được Git bỏ qua.

Đã sửa lỗi mất mã output_truncated khi turn_error đến trước agent_end, lỗi hiển thị bản nháp sau khi sửa và lỗi coi “trích xuất PDF” là ghi file. Bộ test Node qua 200 với OpenSSL, React qua 17, browser dùng sandbox giả lập qua 9 và Rust qua 514 với một staging pilot chưa chạy.

### Chất lượng Qwen3 4B trên Rust CLI

[Kết quả từng nhóm và từng lỗi](../../benchmarks/adaptive/results/quality-1001-1010.json) dùng cùng binary và catalog, seed 1001–1010. Mỗi seed thay số trong cùng năm mẫu câu. Năm seed đầu đã được dùng khi điều chỉnh hướng dẫn. Năm seed sau cho kết quả 11/25 baseline và 20/25 adaptive. Đây là bài kiểm tra độ ổn định theo dữ liệu đầu vào. Model thật chạy qua CLI riêng, ngoài phiên Playwright.

| Nhóm | Baseline | Adaptive | Tool trong test tích hợp |
|---|---:|---:|---|
| Professional | 2/10 | 10/10 | write và csv_aggregate |
| Legal | 10/10 | 10/10 | write và citation_check |
| Office | 0/10 | 9/10 | xlsx_write và xlsx_read |
| Web | 10/10 | 10/10 | write và html_extract |
| Code | 1/10 | 2/10 | calculator nhân rồi trừ |
| Tổng | 23/50 | 41/50 | 5/5 workflow tích hợp |

Rust chọn đúng 50/50 nhóm. Ở nhánh adaptive, model gọi calculator thành công 20 lần cho Professional và 0 lần cho Code. Tám lỗi Code là tính sai biểu thức, một lỗi Office bỏ qua sheet ẩn. Tổng token lần lượt là 74.780 và 124.104 cho baseline và adaptive. Thời gian cộng dồn tương ứng 26,205 s và 27,765 s. Cần tính đến chi phí tăng và việc chỉ adaptive bật kiểm tra định dạng JSON.

Ở seed 1011, [parallel k=2](../../benchmarks/adaptive/results/qwen3-4b-retest-parallel-k2.json) và [sequential k=2](../../benchmarks/adaptive/results/qwen3-4b-retest-sequential-k2.json) đều đạt 2/5 baseline và 4/5 adaptive. Workflow do selector chọn lần lượt đạt 3/5 và 4/5. Các probe phát triển đạt 33/40 và 35/40. Chưa có bằng chứng cho thấy composition cải thiện kết quả. Hai lần dùng provider giả lập đạt 40/40 probe mỗi mode.

Chạy lại từ thư mục Rust với endpoint local. Script chấm trả mã 1 khi có bài sai và vẫn lưu kết quả. Không trộn báo cáo khác binary hoặc catalog, không cộng hai lần cùng seed.

```powershell
$files = foreach ($seed in 1001..1010) {
    $out = Join-Path $env:TEMP "adaptive-$seed.json"
    python -B benchmarks/adaptive/run.py --business --seed $seed --model qwen3-4b-instruct-2507 --api-url http://127.0.0.1:1234/v1 --output $out | Out-Host
    $out
}
python -B benchmarks/adaptive/quality.py @files --output "$env:TEMP/adaptive-quality.json"
```

## Sáu phase

“Đạt local” chỉ áp dụng cho hành vi nêu trong từng dòng. “Một phần” nghĩa là còn thiếu khả năng hoặc bằng chứng để đóng yêu cầu rộng hơn. Các điểm kiểm tra chính nằm trong [CLI E2E](../../tests/harness_e2e.rs), [test tool](../../tests/business.rs) và [kiểm tra đầu ra](../../src/verification.rs).

| Phase | Yêu cầu | Mức | Hành vi và giới hạn |
|---|---|---|---|
| 1 | R01 Phân tích task | Một phần | [Analysis](../../src/adaptive/analysis.rs) suy đoán intent, input/output, ngôn ngữ, độ phức tạp và capability từ câu yêu cầu. Chưa xác thực trên tập yêu cầu tự nhiên đa ngôn ngữ. |
| 1 | R02 Nhiều domain | Đạt local | Tính trọng số cụm từ, chọn nhóm chính và gợi ý phụ. Hòa điểm dùng general. Confidence là tỷ trọng điểm, chưa hiệu chuẩn xác suất. |
| 1 | R03 Dựng harness | Đạt local | [Bộ chọn](../../src/adaptive.rs) ghép workflow, bước làm, lesson và tool theo request. Giới hạn trong catalog được cấp. |
| 1 | R04 Profile model | Một phần | Cấu hình theo ID model, giới hạn schema, dự phòng token, hệ số EN/VI. Chưa đo và chốt từng model local/frontier. |
| 1 | R05 Xếp tool | Một phần | Giữ tool bắt buộc, ưu tiên theo workflow, hoãn schema và dùng tool_search. Chưa đo tỷ lệ bỏ sót và chất lượng xếp hạng. |
| 1 | R06 Context | Một phần | [Runtime](../../src/harness.rs) dành chỗ cho phản hồi, nén observation, ưu tiên lỗi và bằng chứng. Cần quyền read để đọc lại. Chưa chứng minh phục hồi đủ mọi nguồn sau nhiều lần nén. |
| 2 | R07 Kiểm tra | Một phần | Sáu check cấu hình được gồm trường JSON, tổng CSV, trích dẫn, độ phủ bảng tính JSON, DOM tĩnh và giới hạn thay đổi file khai báo. Chưa có judge độc lập. |
| 2 | R08 Sửa lỗi | Đạt local | Một lần sửa câu trả lời không tool. Khi bật repair, có thể sửa một bản nháp do agent vừa ghi, kiểm tra trước ghi và sau ghi. Không sửa file mất, nguồn thay đổi hoặc tự chạy lại side effect. Connected cần bridge. |
| 2 | R09 Tool xác định | Đạt local | [Business](../../src/tools/business.rs) có calculator, csv_aggregate, json_schema, citation_check, html_extract. Khai báo tool không buộc model gọi. |
| 3 | R10 Lesson | Đạt local | Chọn tối đa một lesson theo trigger, ngôn ngữ và model. Chỉ dùng nội dung đã cấp. |
| 3 | R11 Registry | Đạt local | Catalog có schema, revision, SHA-256 tùy chọn, fallback chỉ khi thiếu file. Operator cần bảo vệ file và giá trị ghim. Chưa có dịch vụ ký, phát hành hay rollback tập trung. |
| 3 | R12 Theo dõi workflow | Đạt local | steps là hướng dẫn. milestones bắt buộc tool thành công theo thứ tự khi được cấu hình. Không suy ra đúng nghiệp vụ từ tool thành công. |
| 3 | R13 Phục hồi | Một phần | Yêu cầu đổi chiến lược, chặn hành động lỗi lặp lại và dừng có giới hạn. Chưa tự xây lại kế hoạch thay thế. |
| 4 | R14 Metrics | Đạt local | [Sự kiện có kiểu](../../src/agent/types.rs) ghi lựa chọn, bộ đếm và kết quả kiểm tra cục bộ. Thiếu usage thì benchmark giữ giá trị null. |
| 4 | R15 Realtime | Đạt local | Có adaptive_selection, adaptive_progress, adaptive_metrics. Đã xác minh trình duyệt nhận tiến độ và bộ đếm qua OpenSandbox cho năm nhóm. |
| 4 | R16 Evaluation | Đạt local | [Runner](../../benchmarks/adaptive/run.py) chạy cặp baseline/adaptive với cùng input, workspace riêng, kiểm tra read, route, exit và đúng giá trị JSON. |
| 4 | R17 Harness² | Một phần | [Adapter](../../benchmarks/adaptive/study.py) gọi scheduler gốc cho k=1 hoặc 2. Chỉ hỗ trợ bộ synthetic và chỉnh một file workflow. |
| 5 | Tài liệu | Một phần | [documents](../../src/tools/documents.rs) đọc XLSX và giá trị cache, tạo XLSX một sheet và DOCX đoạn văn, trích text PDF. Chưa có OCR, tính lại workbook, browser hay chạy build/test code độc lập trong bộ check. |
| 6 | Model thật | Một phần | Một model local qua CLI và browser. Một bài LAB trượt tự chấm. Chưa đo trên bộ chính thức hay provider khác. |

## Đối chiếu cơ chế gốc

Các đường dẫn dưới đây nằm trong harness2/core tại commit đã ghim. Có thể kiểm tra lại bằng git show trên clone tham chiếu.

| Harness² | Đường chạy hiện tại |
|---|---|
| tree.py, spec.py | Adapter dùng giao diện Substrate, giới hạn cây ở systemprompt.md tối đa 4096 byte rồi đưa vào workflow. Chưa hỗ trợ toàn bộ cây skill, plugin và cấu hình của executor gốc. |
| schedule.py run_task, recursion.py | Chạy vòng đề xuất, thử và tổng hợp của upstream ở cả hai mode. Mỗi lần thử gọi Rust CLI. Chế độ parallel mô tả lịch recursion, không chứng minh throughput đồng thời. |
| proposer.py, context.py | Editor thêm hướng dẫn định sẵn. Dữ liệu đưa vào bước tổng hợp chỉ tóm tắt việc đọc file và câu trả lời. Chưa khai thác đầy đủ lịch sử tool hoặc dùng model để viết harness. |
| selection.py run_selection | Selector kiểm tra JSON và giá trị từ nguồn synthetic, rồi kiểm tra lợi ích trên seed phát triển khác. Giữ workflow gốc khi thiếu bằng chứng. |
| library.py | Editor trả NO_ENTRY ở bước experience. Không tích lũy kinh nghiệm qua task hay tự xuất bản catalog. |
| judge.py, CLI judge/report | Chấm synthetic bằng hàm grade riêng. Chưa chạy bộ dữ liệu, judge và report chính thức. |

Trong 10 cải tiến, mục ①–⑥ có triển khai runtime ở các mức trên. Mục ⑦ chỉ có phía nhận lesson. Mục ⑧ chạy offline với editor giới hạn. Mục ⑨ cần worker tự học phía sau. Mục ⑩ mới có đánh giá cục bộ. Để nghiệm thu cần kiểm tra release trên staging, chạy cùng benchmark, executor, subset, k, mode và seed cho refinement, judge, report, rồi đánh giá holdout và từng provider theo D-5/D-6. Holdout không đảo ngược kết quả trượt chính thức.

## Bằng chứng thực nghiệm trước tích hợp

| Lượt chạy Qwen3 4B Instruct 2507 | Baseline | Adaptive | Workflow được chọn | Probe đạt |
|---|---:|---:|---:|---:|
| [Parallel k=1, seed 713](../../benchmarks/adaptive/results/qwen3-4b-parallel.json) | 2/5 | 1/5 | 1/5 | 8/20 |
| [Parallel k=2, seed 931](../../benchmarks/adaptive/results/qwen3-4b-parallel-k2.json) | 3/5 | 4/5 | 4/5 | 24/40 |
| [Sequential k=2, seed 931](../../benchmarks/adaptive/results/qwen3-4b-sequential-k2.json) | 3/5 | 4/5 | 4/5 | 24/40 |

Lượt k=1 dùng binary và cấu hình cũ. Hai lượt k=2 dùng cùng năm bài đánh giá, cùng binary và cùng catalog. Dữ liệu phát triển dùng seed 932. Hai nhánh có read và calculator, riêng adaptive có thêm ràng buộc JSON. Các bài dùng input.txt mô phỏng nghiệp vụ. Không thể suy ra tác động riêng của routing, tốc độ, chi phí hay lợi ích thống kê từ kết quả này.

Adaptive định tuyến đúng 5/5 ở cả hai lượt k=2 nhưng không gọi calculator ở năm bài mỗi lượt. Baseline trượt Office và Code. Adaptive trượt Code. Với biểu thức 104 × 3 − 330, kết quả đúng là −18. Adaptive trả 150 và 36, còn workflow được chọn trả 18 và 34317 theo thứ tự parallel và sequential. Runner trả mã 1 đúng quy ước. Kiểm tra JSON không thể phát hiện sai số học.

Với provider giả lập, cả hai mode k=2 qua 5/5 mỗi nhánh và 40/40 probe mỗi mode. Kết quả này kiểm tra tích hợp. Test Rust all-features qua 514, bỏ qua isolated_pilot do cần staging. Bộ mặc định giới hạn ở lib, business và harness_e2e qua 95. Không cộng hai bộ vì có test trùng.

## Chạy lại từ thư mục rust-lightweight-agent

Chuẩn bị Python 3.12+, clone Harness² cạnh thư mục Rust cùng dependencies và endpoint OpenAI-compatible. Bỏ cả --api-url và --model để dùng provider giả lập. Dùng đường dẫn output mới để giữ bằng chứng cũ.

```powershell
$env:ACHL_CONTRACT_DRIVER = (Resolve-Path benchmarks/achl/mock-contract-driver.mjs).Path
cargo test --locked --all-features --no-fail-fast
cargo build --release --locked --features documents
foreach ($mode in 'parallel','sequential') {
    python -B benchmarks/adaptive/run.py --business --seed 931 --study --k 2 --mode $mode --api-url http://127.0.0.1:1234/v1 --model qwen3-4b-instruct-2507 --output "$env:TEMP/adaptive-$mode.json"
    Write-Output "$mode exit $LASTEXITCODE"
}
```

Để tái chạy thử nghiệm selector mới, đổi seed 931 thành 1011. Ưu tiên tiếp theo là kiểm tra tính nhất quán giữa nguồn và kết luận trong tài liệu dài, thu trajectory đầy đủ và đánh giá bằng judge độc lập. Bộ chính thức cần môi trường tương thích, dữ liệu và quyền truy cập provider theo [hướng dẫn upstream](https://github.com/google-research/harness2/blob/6868817518876de8fd170c6a8354daca273b6191/docs/SETUP.md).
