# Tài liệu đi kèm — Đánh giá Code Wiki và nghiệm thu thí điểm

| Trường | Giá trị |
|---|---|
| Mã tài liệu | SPEC-CWIKI-001-EVAL |
| Phiên bản | 1.2 |
| Ngày | 2026-12-13 |
| Đối tượng | Chủ sản phẩm, kỹ sư triển khai, QA, người đánh giá thí điểm và đội vận hành |
| Ngôn ngữ | Tiếng Việt. Khi có mâu thuẫn, [bản tiếng Anh](2026-12-13-code-wiki-evaluation.en.md) có hiệu lực. |
| Trạng thái | Bản thảo chờ chủ sản phẩm duyệt |
| Ghi chú thay đổi | 1.2 (2026-12-13). Bổ sung kiến trúc bộ đánh giá, trình tự chạy job, ranh giới dữ liệu và chẩn đoán L2 ở §§2.1–2.3. 1.1 (2026-12-13). Phụ lục A và B bổ sung ví dụ chẩn đoán, chỉ số truy xuất, thuật toán triển khai và nguồn tham khảo đã xác minh giấy phép MIT (FR-EVAL-43, AC-224..226). 1.0 (2026-12-13). Đặc tả riêng đầu tiên về đánh giá L0–L3, hiệu chuẩn, bằng chứng nghiệm thu, so sánh hồi quy và chuyển giao từ thử nghiệm. |
| Đặc tả chính | [SPEC-CWIKI-001 v1.8](2026-12-09-code-wiki-design.en.md), đặc biệt là §§9–16, 18–20 và Phụ lục B |
| Tài liệu đi kèm | [SP v1.5](2026-12-09-code-wiki-skill-packs.en.md), [GA v1.6](2026-12-09-code-wiki-generation-algorithms.en.md), [FA v1.6](2026-12-09-code-wiki-functional-algorithms.en.md) |

## 0. Quy ước và thẩm quyền của tài liệu

MUST, MUST NOT, SHOULD và MAY mang nghĩa theo RFC 2119. Khi có mâu thuẫn, đặc tả chính có hiệu lực. FR-EVAL-01..05 và FR-EVAL-10..16 vẫn nằm ở §14 của đặc tả chính. Tài liệu này đánh số tiếp các yêu cầu và ca kiểm thử nghiệm thu. Mọi lựa chọn thiết kế bổ sung dưới đây đều do tác giả đề xuất **(author's call)** và đang chờ duyệt. Số đếm là số nguyên. Tỷ lệ nằm trong [0, 1]. So sánh giá trị chưa làm tròn và chỉ làm tròn khi hiển thị.

## 1. Mục đích và phạm vi

Với mỗi repository và profile đã công bố, người đánh giá phải trả lời được bốn câu hỏi. Các liên kết đến mã nguồn có dùng được và wiki có bao quát các fact bắt buộc không? Những nhận định nào có bằng chứng? Người đọc có thể trả lời các câu hỏi tiêu biểu chỉ dựa vào wiki không? Hệ thống tự động đã bỏ sót hành vi quan trọng nào?

Bộ đánh giá áp dụng cho `wiki@1` và `functional@1`, cả hai mức độ chi tiết và mọi ngôn ngữ đã cấu hình. Đầu vào gồm kết quả sinh wiki và bằng chứng thu thập độc lập. Bộ đánh giá không đảm nhiệm việc sinh wiki, không thay đổi Source hay Graph và không tạo thêm hàng đợi hoặc dịch vụ tìm kiếm riêng.

| ID | Điều không được phép |
|---|---|
| AR-EVAL-01 | MUST NOT coi liên kết hợp lệ, tên định danh xuất hiện gần đó, tác vụ thành công hoặc bộ kiểm thử hồi quy đạt là bằng chứng xác nhận một nhận định. |
| AR-EVAL-02 | Bước kiểm tra 41 của GA làm sạch nội dung ở phía writer. MUST NOT dùng phiếu đánh giá, văn bản đã sửa hay điểm số từ bước này làm kết luận L1 độc lập hoặc nhãn hiệu chuẩn. |
| AR-EVAL-03 | MUST NOT quy đổi phép đo bị lỗi, bị tắt, không có dữ liệu hoặc chưa hoàn tất thành điểm tuyệt đối, hoặc âm thầm loại phép đo đó khỏi quyết định nghiệm thu thí điểm. |
| AR-EVAL-04 | Không bao giờ cung cấp cho model trả lời ở L2 đáp án chuẩn, fact ẩn, quyền truy xuất mã nguồn, công cụ của judge hay các câu trả lời trước. Không dùng đáp án thuộc tập thí điểm dành riêng cho nghiệm thu để hướng dẫn writer. |

## 2. Trình tự thực thi và định danh

- FR-EVAL-17. Khi tiếp nhận lượt chạy, chốt manifest gồm workspace, lượt chạy, repo, snapshot, phiên bản graph, phiên bản pack và profile, độ chi tiết, ngôn ngữ, phiên bản cấu hình, phiên bản quy tắc che dữ liệu, bản sửa đổi prompt và quy tắc, định danh model, giới hạn context và cấu hình đánh giá. Lưu khóa trang, mã băm nội dung và lần thử cho từng kết quả cấp trang. Nếu hai profile được sinh riêng, dùng đúng lượt chạy của profile trong phiên bản đã công bố. Khi sinh lại trang, kết luận cũ không còn hiệu lực đối với nội dung mới.
- FR-EVAL-18. Dùng chuỗi job hiện có. Mỗi bước đọc các đầu vào bất biến nêu dưới đây. Khi chạy lại, hệ thống MUST cập nhật đúng bản ghi kết quả hoặc tiếp tục các đơn vị còn thiếu. Kết quả đến muộn từ lần thử cũ không được ghi đè kết quả mới hơn.

| Giai đoạn | Thành phần phụ trách và đầu vào | Đầu ra và giới hạn trách nhiệm |
|---|---|---|
| S9 | Bộ kiểm tra kết quả sinh wiki, gồm cả bước 41 tùy chọn của GA | Bản dự kiến công bố sau khi làm sạch, khoảng dòng nguồn có phân loại, nhãn được phép theo từng lần gọi writer, ID các phần do code sinh, vấn đề phát hiện và số đếm trước khi làm sạch |
| S9b | `page.write` trước khi công bố | Kết quả L0 cấp trang, L1 trên mẫu và tối đa một lần sinh lại nếu bật tùy chọn này. Gắn kết luận cuối với mã băm của bản được chọn. |
| S10 | `repo.publish` | Công bố tập trang đã chọn và các chỉ mục theo FR-PUB-04. Không tác vụ đánh giá nào được chuyển con trỏ công bố sang phiên bản mới. |
| S11 | `repo.evaluate` sau khi công bố | Đánh giá độ bao phủ L0 cấp repository và chạy L2 trên phiên bản công bố đã ghim. Việc công bố phiên bản mới không được chuyển hướng câu hỏi kiểm tra đang chạy. |
| Hoàn tất và rà soát | `run.finalize`, sau đó đến người đánh giá có thẩm quyền | Báo cáo có phiên bản, trạng thái đánh giá hiện tại, lịch sử rà soát chỉ cho phép ghi thêm và quyết định nghiệm thu có thể tái lập. |

- FR-EVAL-19. Trạng thái của từng lớp gồm `pending`, `complete`, `partial`, `failed`, `disabled` và `not_applicable`. Theo dõi hiệu chuẩn riêng. Khi mẫu số bằng không, trả về giá trị JSON `null` kèm lý do. Chỉ được đánh dấu một phép kiểm tra là không áp dụng khi quá trình trích xuất thành công xác nhận không có đối tượng đủ điều kiện. Nếu bộ trích xuất không hỗ trợ hoặc thiếu pack dự kiến hay chỉ mục, ghi nhận phần bằng chứng còn thiếu. Repository không có phép kiểm tra nào đo được không thể đạt nghiệm thu thí điểm.
- FR-EVAL-20. Ghi số đơn vị đã lên lịch, hoàn tất, lỗi, bỏ qua và loại trừ theo từng lý do. Tách riêng kết quả ban đầu, sau sửa và cuối cùng. Trang giữ chỗ do sinh lỗi vẫn thuộc danh sách trang nhưng không đóng góp vào độ bao phủ. Đánh dấu chưa hoàn tất khi thiếu dữ liệu cho phép đo bắt buộc. Nếu đánh giá sau công bố gặp lỗi, phiên bản đã công bố vẫn đọc được và lỗi phải hiển thị rõ.

### 2.1 Kiến trúc bộ đánh giá

Code Wiki Evaluator gồm các bước chạy trong worker hiện có. Mũi tên liền biểu diễn dữ liệu hoặc quyết định trong lượt chạy. Mũi tên đứt biểu diễn tích hợp ngoại tuyến tùy chọn hoặc thuật toán tham khảo. Bốn lớp cung cấp bằng chứng khác nhau cho cùng một báo cáo. Vị trí của chúng trên sơ đồ không hàm ý các lớp chạy đồng thời.

```mermaid
flowchart TD
    W["Generated wiki and citation bindings"] --> E["Code Wiki Evaluator"]
    M["Frozen run manifest"] --> E
    E -->|Every page and repo| L0["L0 · Structural checks"]
    E -->|Selected pages| L1["L1 · Claim verification"]
    E -->|Published index| L2["L2 · QA probes"]
    E -->|Pilot review set| L3["L3 · Golden facts and review"]

    F["Pinned graph and facts"] -->|Eligible keys and ranges| L0
    F -->|Structural decisions| L1
    J["Calibrated judge"] -->|Votes on unresolved claims| L1
    F -->|Probe templates and answer keys| L2
    H["Authorized reviewers"] -->|Proof and ratings| L3

    L0 --> R["Versioned evaluation report"]
    L1 --> R
    L2 --> R
    L3 --> R
    R --> G{"Pilot quality gate"}
    G -->|Threshold missed| X["Fail"]
    G -->|Evidence missing only| Y["Incomplete"]
    G -->|All gates demonstrated| Z["Pass"]

    P["Promptfoo"] -.->|Optional offline cases| E
    I["LlamaIndex metrics"] -.->|Retrieval formulas| L2
```

| Khối | Nơi thực thi | Đầu vào và trách nhiệm | Kết quả cho bước tiếp theo |
|---|---|---|---|
| Wiki đã sinh và manifest | Tiếp nhận, lập kế hoạch và S9 | Bước tiếp nhận ghim các phiên bản. Bước lập kế hoạch chốt mẫu. Writer gắn các khoảng dòng được phép theo từng lần gọi và ID fact theo từng phần do code sinh. | Bộ đánh giá đọc bản đã làm sạch, mã băm của bản đó và manifest. Các bản nháp trước được giữ lại để phân tích hồi quy. |
| Graph và fact | Kho fact hiện có | Bộ đánh giá đọc cùng snapshot và phiên bản graph đã dùng để sinh wiki. | L0 nhận các khóa đủ điều kiện, L1 nhận fact theo phạm vi, L2 chuẩn bị câu hỏi và đáp án riêng. Model trả lời ở L2 không được truy cập kho này. |
| L0 | S9b và S11 | Cấp trang kiểm tra liên kết đã hiển thị. Cấp repository đối chiếu fact đủ điều kiện với mục hiển thị trên các trang đã công bố. | Kết quả theo trang, mẫu số từng phép kiểm tra, khóa còn thiếu và cảnh báo cấp repository (§3). |
| L1 và judge | S9b | Code kết luận các nhận định cấu trúc khi đủ bằng chứng. Judge nhận từng nhận định còn lại và những khoảng dòng đã che dữ liệu. Hiệu chuẩn quyết định kết quả có được dùng để kích hoạt hành động hay không. | Phiếu đánh giá, kết luận, điểm trang, điều kiện gắn nhãn và quyết định sửa tùy chọn (§4). |
| L2 | S11 | Bộ chạy câu hỏi kiểm tra truy xuất các mục đã công bố. Chỉ bộ chấm điểm nhận đáp án chuẩn. | Dấu vết truy xuất theo câu hỏi, kết quả so đáp án theo kiểu dữ liệu và độ chính xác tổng hợp (§5 và Phụ lục A.4). |
| L3 | Rà soát sau công bố | Người đánh giá kiểm tra bằng chứng nguồn đã ghim và bản wiki tương ứng. | Độ bao phủ bộ fact chuẩn, phân bố mức đánh giá và các mục chưa xử lý (§6). |
| Báo cáo và điều kiện nghiệm thu | Khi hoàn tất và khi cập nhật kết quả rà soát | Ghép lần thử cuối được chọn, trạng thái các lớp, hiệu chuẩn và phiên bản rà soát theo định danh trong FR-EVAL-17. | Lưu quyết định và lý do theo repo và profile. API và trình xem đọc cùng phiên bản (§7). |

Promptfoo có thể chạy từng ca kiểm thử độc lập trên fixture. LlamaIndex cung cấp công thức tham khảo để đo truy xuất. LangChain có thể phân tích đầu ra có cấu trúc nếu sản phẩm đã dùng thư viện này. Các công cụ này đều tùy chọn và không có quyền công bố wiki, phê duyệt nghiệm thu hay bỏ qua kiểm tra quyền truy cập model. Phụ lục B ghim mã nguồn và giấy phép của từng công cụ.

### 2.2 Thứ tự thực thi và phạm vi ảnh hưởng của lỗi

Sơ đồ trình tự mô tả một profile của một repository. Lặp phần xử lý trang cho từng trang trong kế hoạch. Bước công bố chờ kết quả được chọn của toàn bộ tập trang. Mỗi trang chỉ được sinh lại tối đa một lần nếu bật tùy chọn này.

```mermaid
sequenceDiagram
    participant W as page.write
    participant E as Evaluator
    participant D as Evaluation store
    participant P as repo.publish
    participant S as Published search
    participant R as Report and review
    W->>E: S9 candidate, hash and evidence bindings
    E->>E: S9b L0 page checks and sampled L1
    E->>D: Save initial attempt, verdicts and calibration ID
    opt Calibrated page failure and repair enabled
        E-->>W: Request one regeneration with feedback
        alt Valid new candidate
            W->>E: New hash after S9 validation
            E->>E: Repeat S9b once
            E->>D: Select rechecked attempt and retain initial results
        else Regeneration fails
            E->>D: Retain prior valid candidate and warning
        end
    end
    W->>P: Selected page set after all page jobs finish
    P->>S: Stage index documents for the candidate run
    alt Pages and indexes ready
        P->>P: S10 switch publication pointer atomically
        P->>E: Schedule S11 with pinned publication ID
        E->>S: Retrieve sections for each selected probe
        S-->>E: Ranked sections from that publication
        E->>D: Save repo L0 and L2 results or explicit gaps
        D-->>R: Final selected results and layer states
        R->>R: Compute provisional decision
        R->>D: Append authorized L3 review decisions
        D-->>R: Recompute report revision and pilot decision
    else Publication fails
        P-->>R: Keep previous publication and report the failed run
    end
```

Nếu S10 lỗi, tuyệt đối không chuyển S11 sang wiki trước đó. Khi S10 thành công, wiki đã công bố vẫn đọc được ngay cả khi chỉ mục không khả dụng hoặc đã hết ngân sách model. Ghi nhận lớp bị ảnh hưởng là hoàn tất một phần hoặc thất bại. Nếu còn thiếu lượt rà soát bắt buộc, quyết định nghiệm thu là chưa đủ bằng chứng, trừ khi đã có phép đo hoàn tất khác không đạt. Lượt rà soát sau cập nhật phiên bản báo cáo mà không thay đổi nội dung trang.

### 2.3 Ranh giới dữ liệu và chẩn đoán L2

Sơ đồ sau mô tả chi tiết khối L2. Đáp án chuẩn đi thẳng đến bộ chấm điểm. Model chỉ thấy câu hỏi và phần văn bản truy xuất được nằm trong giới hạn context.

```mermaid
flowchart TD
    F["Frozen eligible facts and pack templates"] --> Q["Build and select probes"]
    Q -->|Question and publication ID| S["Search wiki · top five sections"]
    Q -->|Expected value and type| C["Typed scorer"]
    S -->|Ranked IDs and anchors| T["Retrieval diagnostics"]
    S -->|Hits| B["Trim sections to budget"]
    B -->|Retained spans| T
    B -->|Question and visible text| A["Answer model · one call"]
    A -->|Answer or abstention| C
    S -->|Successful search with no hits| N["Unanswered miss"]
    N --> C
    S -->|Index or access failure| U["Record operational gap"]
    A -->|Retries exhausted| U
    C -->|Correct or missed| R["L2 report"]
    T -->|Hit, recall, rank and retention| R
    U -->|Partial or failed| R
```

Khi câu trả lời sai, kiểm tra lần lượt các dòng dưới đây. Bước đầu tiên thiếu bằng chứng là nơi cần điều tra.

| Câu hỏi kiểm tra | Nếu không đạt |
|---|---|
| Fact dự kiến có bằng chứng nguồn đã được xác nhận độc lập không? | Rà soát bước trích xuất và bộ fact chuẩn. Fact bị thiếu có thể khiến hệ thống không tạo được câu hỏi kiểm tra. |
| Fact làm bằng chứng có hiển thị trong đúng phiên bản wiki được chọn không? | Kiểm tra kế hoạch trang, việc cắt nội dung, trích dẫn và mã băm trang đã công bố. |
| Tìm kiếm có trả về anchor phù hợp không? | Kiểm tra chỉ mục đã ghim, bộ lọc profile và thứ hạng. |
| Đoạn chứa bằng chứng có đến được model không? | Kiểm tra việc cắt ngắn và phân bổ context. |
| Câu trả lời có khớp đáp án theo kiểu dữ liệu không? | Đối chiếu văn bản model nhận được với bằng chứng nguồn trước khi quy lỗi cho bước sinh wiki, trả lời hoặc chấm điểm. |

## 3. L0 — Tính toàn vẹn của cấu trúc và độ bao phủ

- FR-EVAL-21. Với từng trích dẫn nguồn hiển thị, xác định đường dẫn chuẩn trong repository, snapshot, khoảng dòng đánh số từ một tính cả hai đầu, lần gọi hoặc fact đã sinh ra trích dẫn và anchor của trang. Kiểm tra tệp trên snapshot đã lập chỉ mục, tuyệt đối không dùng nhánh có thể thay đổi. Khoảng dòng phải thỏa `1 <= start <= end <= line_count`. Loại tệp bị loại trừ, đích không xác định và khoảng dòng sai định dạng trước khi hiển thị (AR-1). Tham chiếu chỉ đến tệp, nếu được phép, có thể chứng minh tệp tồn tại. Báo cáo riêng và không bao giờ dùng nó làm bằng chứng cấp dòng. Ghi nhận cả các trích dẫn bị loại dù trang công bố đã sạch lỗi.
- FR-EVAL-22. Với trích dẫn của writer, kiểm tra đường dẫn có trùng và khoảng dòng có giao với bằng chứng được phép của chính lần gọi sinh ra văn bản hay không, kể cả khi viết từng mục hoặc sửa nội dung. Với dòng do code sinh, kiểm tra fact hoặc bằng chứng graph tạo ra dòng đó và khoảng dòng tương ứng. Không thêm các nhãn này vào tập được phép của writer. Báo cáo số đếm ban đầu và cuối cùng cho phần writer, phần do code sinh và toàn bộ đầu ra. Tính validity bằng số lượt trích dẫn hợp lệ / tổng số lượt trích dẫn và grounding bằng số lượt trích dẫn có căn cứ / tổng số lượt trích dẫn. Trích dẫn không hợp lệ không thể được tính là có căn cứ. Áp dụng riêng quy tắc đường dẫn được phép trong đặc tả chính cho trích dẫn chỉ đến tệp, tách khỏi kiểm chứng cấp dòng. Nghiệm thu sử dụng số đếm tổng hợp cuối cùng. Hiển thị thêm G2 riêng của writer để phát hiện khi các bảng do code sinh làm lu mờ lỗi của writer.
- FR-EVAL-23. Với mỗi phép kiểm tra `each_mentioned_in` đang bật của SP, liệt kê từng khóa fact đủ điều kiện, không trùng lặp, từ kho fact đã ghim **trước khi** đọc trang. Chỉ tìm trong các loại tài liệu đã khai báo cho phép kiểm tra đó và thuộc cùng profile. Chấp nhận khóa hiển thị hoặc mục hiển thị có thông tin nguồn gốc chứng minh nó gắn với đúng khóa. Danh sách tệp, phạm vi của planner, marker ẩn, trang chỉ mục chỉ dùng để điều hướng, chuỗi con không liên quan hoặc trang lỗi đều không chứng minh độ bao phủ. Lưu khóa trang và anchor khớp, khóa thiếu và trạng thái bộ trích xuất. Một khóa lặp trên năm trang chỉ tính một lần. Độ bao phủ của từng phép kiểm tra bằng số khóa phân biệt đã được đề cập / số khóa phân biệt đủ điều kiện.
- FR-EVAL-24. Kiểm tra loại tài liệu bắt buộc, các mục H2 bắt buộc, mục trống, khóa trùng, chu trình trong quan hệ cha–con, trang mồ côi, anchor nội bộ bị lỗi và contract chưa phân giải. Phân giải liên kết giữa các profile theo đúng cây wiki đã công bố, nhưng không dùng nội dung của profile khác để tính độ bao phủ cho profile này. Thông báo cố định ở mục trống chỉ bảo toàn cấu trúc. Ghi từng lỗi kèm trang và anchor nếu có.

| Phép kiểm tra Functional (FA-EVAL-01) | Vị trí bắt buộc |
|---|---|
| Màn hình | Mục trong Screen Specification hoặc Feature |
| Điểm vào của thao tác ghi | Use case, kể cả use case được gộp vào trang theo FA-PRF-03 |
| Quy tắc nghiệp vụ | Mục trong danh mục quy tắc |
| Vai trò | Trang Actors |
| Chuyển trạng thái | Mục trong Lifecycle khớp thực thể, trường và chiều chuyển |
| Vấn đề chưa xác định còn mở | Mục trong Open Questions |

Với FA-EVAL-04, báo cáo thêm các mục trong Brief theo độ tin cậy, số câu bị loại, các vấn đề chưa xác định theo loại và trạng thái, số quyết định đồng thuận / số lần thử đặt tên, số luồng bị cắt / số use case và số lần thay bằng template / số vị trí đủ điều kiện diễn đạt. Tách các vị trí của query chỉ dùng template khỏi trường hợp phải dùng template dự phòng khi model không đáp ứng. Việc khớp tên test với kịch bản chỉ là ước tính, không bao giờ là kết quả thực thi test.

## 4. L1 — Kiểm chứng từng nhận định

- FR-EVAL-25. Chốt mẫu từ các trang nội dung trong kế hoạch theo từng repository và profile. Với `all`, chọn toàn bộ. Với `sample`, chọn tất cả trang có mức quan trọng cao, sau đó bổ sung cho đến khi có ít nhất `ceil(eval.l1_ratio × eligible_pages)` trang, theo thứ tự tăng dần của mã băm SHA-256 tính trên mảng JSON chuẩn hóa gồm repo, snapshot, profile, ngôn ngữ và khóa trang. Tỷ lệ mặc định là 0.30. Báo cáo mẫu thực tế và những trang bị loại vì không phải trang nội dung. Giữ trang đã chọn trong mẫu ngay cả khi sinh lỗi. Với `off`, bỏ qua L1 và không kích hoạt các hành động của L1.
- FR-EVAL-26. Chia Markdown cuối cùng thành các đơn vị bằng chứng được đánh số, có anchor ổn định trên trang và vị trí trong văn bản gốc. Trích xuất dưới dạng JSON để tách từng khẳng định độc lập trong văn xuôi, mục danh sách và ô bảng. Suy ra nhận định trong các dòng do code sinh và các cạnh graph trực tiếp từ liên kết dữ liệu tương ứng. Bảo toàn chủ thể, vị từ, đối tượng, chiều quan hệ, mức độ khẳng định, điều kiện, phủ định và phạm vi. Gắn mỗi nhận định với khoảng dòng được trích dẫn riêng hoặc dòng Sources của đoạn văn. Loại tiêu đề, nội dung điều hướng và khối mã khỏi phần chấm văn xuôi. Mỗi đơn vị đủ điều kiện phải có nhận định hoặc lý do rõ ràng vì sao không chứa nhận định. Nếu không phân tích được một đơn vị, phép đo chỉ hoàn tất một phần. Khẳng định thiếu bằng chứng trích dẫn nhận kết luận `unverifiable`.

| Nhận định | Dữ liệu để code xét trước | Lỗi nhận định cần tránh |
|---|---|---|
| A gọi B | ID đã phân giải và vị trí gọi có hướng | Khớp riêng tên trong tệp khác |
| Handler cung cấp một route | Phương thức, route, tên handler đầy đủ và dịch vụ sở hữu | URL tương tự nhưng khác phương thức HTTP |
| R được thực hiện U | Ma trận quyền và điều kiện kiểm tra tương ứng trên server | Chỉ dựa vào việc UI hiển thị thao tác |
| Trạng thái hoặc quy tắc kiểm tra dữ liệu | Thực thể, trường, cạnh, phép so sánh, giới hạn và đơn vị | Đảo chiều chuyển trạng thái hoặc bỏ sót giá trị biên |
| Hành vi khi có ngoại lệ hoặc khóa dữ liệu | Điểm vào, vị trí phát sinh ngoại lệ có thể đi tới, nguồn gốc dữ liệu đọc và handler | Dùng mô tả của thao tác ghi có khóa cho thao tác xem không khóa |
| Thông báo hiển thị | Handler UI tương ứng và nội dung hiển thị | Dùng thông báo server thay cho nội dung client đã ghi đè |

- FR-EVAL-27. Code kết luận một nhận định cấu trúc khi bằng chứng khớp chính xác hoặc cho thấy giá trị mâu thuẫn rõ ràng. Đường đi suy luận, graph chưa đầy đủ hoặc việc không tìm thấy cạnh tương ứng không chứng minh mâu thuẫn. Với nhận định có bằng chứng nhưng chưa thể kết luận, áp dụng FR-EVAL-11..13. Nếu không có bằng chứng hợp lệ, không gọi judge. Ghi nguồn quyết định, ID fact, tham chiếu khoảng dòng và lý do.
- FR-EVAL-28. Gửi từng nhận định cùng đúng các đoạn mã được trích dẫn đã che dữ liệu cho từng judge với temperature 0. Dùng ngân sách thực tế của judge theo FR-GEN-74 và §16.5, tối đa 200 token đầu ra cho mỗi kết luận. Nếu bằng chứng không vừa ngân sách, đánh dấu nhận định là không thể kiểm chứng với lý do `evidence_over_budget`. Yêu cầu JSON theo mẫu bên dưới. Để phiếu có giá trị kết luận, phải xác minh đoạn trích không rỗng, liên tục và nằm trong một khoảng dòng đã cung cấp. Chỉ chuẩn hóa ký tự kết thúc dòng. Nếu đoạn trích bị thiếu, bịa đặt hoặc nằm ngoài khoảng dòng, hạ phiếu xuống mức không thể kiểm chứng. Không bao giờ tìm bằng chứng ở các dòng lân cận.

~~~json
{"verdict":"supported","quote":"return session.scalar(query)"}
~~~

- FR-EVAL-29. Dùng số phiếu lẻ theo cấu hình (mặc định 3). Thay đổi thứ tự bằng chứng và cách diễn đạt prompt. Luân phiên các model được phép nếu có. Cần hơn một nửa tổng số phiếu đã cấu hình cùng đưa ra một kết luận. Nếu không đạt đa số, kết luận không thể kiểm chứng. Lần gọi thất bại sau khi hết lượt thử lại không được làm giảm mẫu số. Đánh dấu hoàn tất một phần khi có sự cố vận hành ảnh hưởng đến phép đo. Ghi `self_judged` khi có ít nhất một judge trùng với writer. Nhận định cấu trúc đã được code kết luận không cần gọi judge.
- FR-EVAL-30. Hiệu chuẩn đúng cấu hình judge bằng các nhận định đúng từ fact và golden fact đã được gán nhãn độc lập, cùng các nhận định sai tạo bằng cách thay đổi phương thức, đích, đường dẫn, số, chiều hoặc điều kiện. Đối chiếu lại từng biến thể với bằng chứng và loại trường hợp mơ hồ. Không dùng chung mẫu hiệu chuẩn và mẫu chấm nghiệm thu. Ghi ma trận nhầm lẫn giữa nhóm mâu thuẫn và nhóm còn lại, cỡ mẫu, precision `TP/(TP+FP)`, recall `TP/(TP+FN)` và tỷ lệ khớp chính xác với nhãn trong ba loại kết luận. Hiệu chuẩn lại khi đổi model, prompt, cách bỏ phiếu, phiên bản quy tắc che dữ liệu hoặc quy tắc đánh giá, đồng thời hiệu chuẩn hằng tuần trên một mẫu. Khi precision bị thiếu, hết hiệu lực, không xác định hoặc thấp hơn `eval.judge_min_precision` (mặc định 0.85), tắt gắn nhãn và sửa trang theo L1. Hiển thị điểm kèm trạng thái chưa hiệu chuẩn. Ngay cả khi model tự đánh giá, điểm vẫn cần hiệu chuẩn.
- FR-EVAL-31. Faithfulness của trang bằng `S/(S+C+U)`, trong đó S là số nhận định có bằng chứng xác nhận, C là số nhận định mâu thuẫn và U là số nhận định không thể kiểm chứng. Điểm trung bình của repo là trung bình cộng điểm các trang đã đo. Tỷ lệ nhận định mâu thuẫn của repo bằng `sum(C)/sum(S+C+U)`. Báo cáo cả hai mẫu số, các trang đã chọn nhưng chưa có điểm và số liệu theo từng profile. Trang đã đánh giá đầy đủ bằng judge đã hiệu chuẩn sẽ nhận nhãn độ tin cậy thấp nếu có bất kỳ mâu thuẫn nào hoặc faithfulness thấp hơn `eval.page_min` (0.80). Nếu `eval.repair_on_fail` là true, sinh lại một lần với phản hồi là các nhận định mâu thuẫn, chạy lại S9 và S9b rồi công bố bản đã kiểm tra lại theo quy tắc xác thực thông thường. Nếu sinh lại thất bại, giữ bản hợp lệ trước đó và cảnh báo của bản này. Không bao giờ lên lịch sửa lần hai hoặc tính cả hai lần thử vào điểm trung bình cuối.

## 5. L2 — Người đọc có thể trả lời câu hỏi từ wiki không?

- FR-EVAL-32. Tạo câu hỏi theo template của SP và FA-EVAL-03 từ các fact đủ điều kiện, có bằng chứng và biết trước đáp án. Thực hiện trước khi tìm kiếm. Chốt ID câu hỏi, nội dung, ngôn ngữ, profile, khóa fact, kiểu đáp án, bằng chứng và năng lực nghiệp vụ. Loại câu hỏi mơ hồ có nhiều đáp án không tương thích và báo cáo các trường hợp bị loại. Với câu hỏi có đáp án dạng tập hợp, thu thập đủ các phần tử phù hợp. Loại trùng theo profile, template và khóa fact. Chọn tối đa 50 câu hỏi cho mỗi repository tính chung tất cả profile. Lần lượt chọn từ các nhóm theo profile và loại fact với thứ tự ổn định, sau đó theo thứ tự mã băm của ID câu hỏi. Ghi nhận nhóm chưa được lấy mẫu. Trang bị thiếu không bao giờ là lý do loại câu hỏi.
- FR-EVAL-33. Dùng `search_wiki` trên đúng lượt chạy đã công bố, repo, ngôn ngữ và profile. Truy xuất năm mục đứng đầu, cắt theo ngân sách thực tế theo thứ tự xếp hạng và ghi khóa, anchor, điểm số. Lọc trước khi xếp hạng. Với mỗi câu hỏi, gọi model trả lời một lần với temperature bằng không và chỉ cung cấp câu hỏi cùng các mục đó. Khi không có kết quả, ghi một lần không trả lời được và tính sai mà không gọi model. Không bao giờ tìm trong mã nguồn, để lộ đáp án chuẩn hoặc đi theo liên kết. Nếu đã có ánh xạ độc lập, ghi lại việc hệ thống có tìm được anchor chứa đáp án hay không.
- FR-EVAL-34. Chấm bằng code. Chuẩn hóa Unicode về NFC và gộp khoảng trắng. Giữ nguyên chữ hoa, chữ thường của định danh, đường dẫn và giá trị phân biệt hoa thường. Sau chuẩn hóa, so khớp chính xác giá trị boolean, số kèm đơn vị, phương thức, định danh và tập hợp không xét thứ tự. Với văn bản tự do, chuẩn hóa hoa thường bằng case-fold, tách từ Unicode rồi so khớp chính xác văn bản đã chuẩn hóa trước. Sau đó dùng F1 trên đa tập token với công thức `2 × shared_tokens / (expected_tokens + actual_tokens)` và ngưỡng ≥0.85. Loại đáp án thay đổi số, phủ định hoặc toán tử so sánh trước khi so khớp gần đúng. Template MUST khai báo các từ biểu thị khẳng định và phủ định theo ngôn ngữ hoặc dùng so khớp chính xác. Đáp án rỗng và việc từ chối trả lời đều tính sai. Độ chính xác bằng số câu đúng / số câu được chọn. Báo cáo riêng các trường hợp không có kết quả, trả lời sai, từ chối trả lời và lỗi vận hành. Nếu chỉ mục lỗi hoặc provider hết lượt thử lại, L2 chỉ hoàn tất một phần. LLM không bao giờ tự chấm câu trả lời.
- FR-EVAL-35. Chạy mọi câu hỏi trên chỉ mục đã ghim ngay cả khi đã có phiên bản công bố mới hơn. Không tính kết quả từ snapshot lỗi thời hoặc kết quả không được phép truy cập. Theo FA-BRF-41, nếu một năng lực nghiệp vụ có phép đo hoàn chỉnh với độ chính xác dưới 0.5 hoặc bị người đọc gắn cờ, chuyển năng lực đó sang trạng thái suy luận trong Brief tiếp theo và tạo một mục chưa xác định. Không có câu hỏi nghĩa là chưa biết chất lượng, không tự động kết luận thất bại.

## 6. L3 — Rà soát thí điểm và phản hồi

- FR-EVAL-36. Đăng ký ít nhất 20 golden fact độc lập cho mỗi repository thí điểm trong cấu hình repo. Mỗi mục gồm một khẳng định và một hoặc nhiều khoảng dòng làm bằng chứng. Chốt phiên bản và các profile áp dụng trước khi chạy. Kiểm tra bằng chứng trên snapshot của lượt chạy. Bằng chứng lỗi thời cần được rà soát và khiến quyết định chưa thể hoàn tất. Người đánh giá đánh dấu từng fact là `covered`, `partial`, `wrong` hoặc `missing`, kèm trang và anchor cho mọi kết quả khớp. Một khẳng định đầy đủ điều kiện và không có cách diễn đạt nào mâu thuẫn được tính một lần khớp. Golden recall bằng số lần khớp / toàn bộ golden fact áp dụng. Khớp một phần không tính là đạt.
- FR-EVAL-37. Rà soát mẫu L1 cùng những trang chủ đợt thí điểm chọn để kiểm tra hành vi quan trọng còn thiếu. Ghi một kết quả theo thang đánh giá cho mỗi cặp trang và người đánh giá, kèm bằng chứng và lý do. Dùng `correct`, `partly`, `wrong` hoặc `missing-important`. Báo cáo phân bố và điểm mô tả riêng, với trọng số tương ứng 1, 0.5, 0 và 0. Người đánh giá được chỉ định giải quyết bất đồng trước khi chốt. Các mục thiếu nội dung quan trọng vẫn hiển thị bên cạnh điểm.
- FR-EVAL-38. Người đọc gửi cờ báo lỗi qua route phản hồi hiện có. Xác định trang và anchor trong workspace được phép truy cập, đồng thời gắn lượt chạy và mã băm nội dung mà người đọc đã xem. Nếu anchor di chuyển, giữ cờ trên phiên bản ban đầu. Xem phản hồi là dữ liệu không đáng tin cậy và cung cấp cho writer tiếp theo các cờ liên quan đã che dữ liệu để kiểm chứng. Cờ báo lỗi là tín hiệu cần rà soát, không tự động xác lập mâu thuẫn hay trực tiếp sửa trang.

## 7. Quy tắc ra quyết định và hợp đồng dữ liệu báo cáo

### 7.1 Điều kiện nghiệm thu thí điểm

- FR-EVAL-39. Áp dụng FR-EVAL-05 cho từng repository thí điểm và từng profile được bật. Báo cáo cả kết quả tổng hợp và phạm vi không đạt. Điểm trung bình giữa các repository hoặc profile không thể bù cho một phép kiểm tra không đạt. Quyết định nghiệm thu thí điểm độc lập với việc wiki đã cho phép đọc hay chưa.

| Chỉ số | Điều kiện đạt | Bằng chứng |
|---|---:|---|
| Tính hợp lệ của trích dẫn cuối cùng | 100% | Số lượt trích dẫn ở L0 |
| Tỷ lệ trích dẫn cuối cùng có căn cứ | ≥90% | Kết quả đối chiếu bằng chứng ở L0 |
| Độ bao phủ | ≥90% cho từng phép kiểm tra áp dụng của pack hoặc profile | Các khóa đủ điều kiện và khóa thiếu ở L0 |
| Faithfulness trung bình của các trang | ≥0.85 | Mẫu L1 đã đánh giá đầy đủ và hiệu chuẩn |
| Tỷ lệ nhận định mâu thuẫn | ≤2% | Số nhận định ở L1 đã đánh giá đầy đủ và hiệu chuẩn |
| Độ chính xác khi trả lời câu hỏi kiểm tra | ≥75% | Kết quả L2 đầy đủ |
| Tỷ lệ bao phủ golden fact | ≥70% | Bộ dữ liệu thí điểm L3 đã chốt kết quả rà soát |

- `fail` khi bất kỳ chỉ số đủ điều kiện nào đã đo đầy đủ nhưng không đạt ngưỡng. Liệt kê cả các phép đo chưa hoàn tất.
- `incomplete` khi không có chỉ số đã đo nào vi phạm ngưỡng nhưng một lớp bắt buộc còn thiếu bằng chứng, hiệu chuẩn, chứng cứ hợp lệ hoặc dữ liệu thí điểm đủ lớn.
- `pass` chỉ khi có đủ bằng chứng đạt tất cả ngưỡng bắt buộc. Áp dụng cùng thứ tự ưu tiên cho quyết định tổng hợp. Lượt chạy thông thường ngoài thí điểm có thể không có rà soát L3 và không thể tuyên bố đạt nghiệm thu thí điểm.
- Chính sách công bố vẫn tuân theo FR-EVAL-02 của đặc tả chính. Độ bao phủ dưới ngưỡng `eval.repo_min_coverage` đã cấu hình (mặc định 0.90) sẽ tạo cảnh báo. Nhãn trên trang tuân theo §4. Riêng việc không đạt nghiệm thu thí điểm không khiến repository bị gỡ khỏi danh sách đã công bố. AR-1 vẫn cấm hiển thị liên kết không hợp lệ cho người đọc.

**Ví dụ tính điểm.** Hai trang có số lượng (S,C,U) lần lượt là (9,1,0) và (4,0,1). Điểm trung bình là (0.90 + 0.80)/2 = 0.85. Tỷ lệ nhận định mâu thuẫn là 1/15, khoảng 6.67%. Với judge đã hiệu chuẩn, trang thứ nhất nhận nhãn cảnh báo. Trang thứ hai không nhận nhãn vì 0.80 bằng ngưỡng cấp trang. Đợt thí điểm không đạt do tỷ lệ mâu thuẫn dù faithfulness trung bình đạt ngưỡng.

### 7.2 Lưu trữ, giao diện tích hợp và UI

- FR-EVAL-40. Mở rộng các bản ghi tại §19 của đặc tả chính. Với `eval_result`, lưu profile, phạm vi (trang hoặc repo), lần thử, mã băm đầu vào, trạng thái, mốc thời gian, chỉ số và tham chiếu đến chi tiết. Bảo đảm chỉ có một dòng hiện hành cho mỗi tổ hợp lượt chạy, repo, profile, lớp, phạm vi, khóa trang và lần thử. Dùng khóa phạm vi đã chuẩn hóa, khác null cho các dòng cấp repo. Từ chối mã băm xung đột trong cùng lần thử. Giữ các lần thử trước và đánh dấu lần cuối được chọn. Lưu phân bố phiếu và ID hiệu chuẩn trong phần chi tiết. Quản lý phiên bản quyết định theo từng người đánh giá và đối tượng được đánh giá. Tái sử dụng `judge_calibration`, `golden_fact` và `review_item`. Lưu các tệp kết quả lớn đã che dữ liệu trong kho báo cáo mã hóa hiện có.
- FR-EVAL-41. Mở rộng `GET /api/runs/{id}/report` để trả về manifest, trạng thái các lớp, mẫu số, các mục thiếu, thông tin hiệu chuẩn, số token và lượt gọi, chi phí nếu có đo, thời gian, lỗi, các mục bị loại và lý do quyết định. Báo cáo JSON trên S3 phải cùng phiên bản. Khi đọc, ghép kết quả đánh giá để cung cấp bản tóm tắt tương ứng của trang qua `list_pages` và `read_page`. Không bao giờ ghi lại Markdown đã công bố. Phản hồi dưới đây là một phần kết quả của một trang, không đại diện cho toàn bộ lượt chạy.

~~~json
{
  "profile": "wiki@1",
  "page_key": "orders/api",
  "layer": "L1",
  "state": "complete",
  "attempt": 1,
  "selected": true,
  "calibrated": true,
  "self_judged": false,
  "claims": {"supported": 9, "contradicted": 1, "unverifiable": 0},
  "faithfulness": 0.9,
  "low_confidence": true,
  "reasons": ["contradicted"]
}
~~~

| Thao tác | Hợp đồng dữ liệu |
|---|---|
| GET/PUT `/api/workspaces/{ws}/repos/{repo}/settings` | Dùng golden fact và cấu hình hiện có. Từ chối khoảng dòng bằng chứng không hợp lệ và đường dẫn repo không được phép truy cập. |
| POST `/api/workspaces/{ws}/feedback` | Dùng page_key, anchor và text hiện có. Gắn lượt chạy ở phía server. Từ chối đích không xác định hoặc không được phép truy cập. |
| PUT `/api/runs/{id}/evaluation/reviews/{review_id}` **(author's call)** | Thao tác đề xuất dành riêng cho người đánh giá. Nhận repo, profile, loại đối tượng, khóa đối tượng, mã băm nội dung, mức đánh giá, tham chiếu bằng chứng, lý do và phiên bản dự kiến. Trả về phiên bản đã lưu. Gửi lại cùng yêu cầu cho cùng kết quả và không tạo bản ghi trùng. Trả 409 nếu đầu vào đã cũ và 422 nếu mức đánh giá hoặc bằng chứng không hợp lệ. Dùng thao tác rà soát sẵn có của sản phẩm nếu tương đương. |

- UI-EVAL-01. Ở cuối trang, hiển thị trạng thái lấy mẫu, faithfulness, số nhận định mâu thuẫn/tổng số, độ tin cậy và liên kết đến bằng chứng hoặc lý do chưa có điểm. Hiển thị riêng chỉ báo chưa hiệu chuẩn và tự đánh giá. Giữ chức năng Report inaccuracy theo quyền của workspace.
- UI-EVAL-02. Báo cáo lượt chạy cho phép lọc theo repo, profile, lớp, trạng thái và vấn đề. Hiển thị mục thiếu trong độ bao phủ, bằng chứng của nhận định, anchor truy xuất được, quyết định của người đánh giá và chênh lệch so với mốc đối chiếu. Hiển thị nhãn chữ cùng màu sắc. Người đọc không có quyền xem nguồn chỉ thấy phần tóm tắt được phép.

### 7.3 Yêu cầu vận hành

- NFR-EVAL-01. Kiểm tra quyền theo workspace, repository và mức phân loại dữ liệu đối với job, lựa chọn model, tìm kiếm, tệp kết quả, bằng chứng và mọi thao tác đọc hoặc ghi. Kiểm tra lại quyền tại thời điểm truy cập. Che dữ liệu trước khi tạo prompt, ghi cache, lưu trữ và hiển thị. Coi mọi nội dung nguồn, trang và phản hồi là dữ liệu không đáng tin cậy. Không ghi prompt, trích đoạn hoặc mã nguồn thô vào log. Áp dụng NFR-01..08 của đặc tả chính và chính sách lưu giữ cho mọi bản sao dữ liệu đánh giá.
- NFR-EVAL-02. Tái sử dụng các giới hạn, lease, cơ chế hủy, slot model và cách thử lại theo FR-JOB. Tính cả trích xuất, bỏ phiếu, hiệu chuẩn, sửa tùy chọn và câu hỏi kiểm tra khi ước tính. Ngừng tạo lượt gọi mới khi bị hủy hoặc hết ngân sách và báo cáo công việc còn lại. Không bao giờ chuyển sang provider chưa được phép. Xóa tệp kết quả đánh giá cùng lượt chạy tương ứng và giữ dấu vết kiểm toán bắt buộc không chứa nội dung.
- NFR-EVAL-03. Phải có thể tái lập từng kết quả từ manifest cùng đầu vào đã che dữ liệu được ghi nhận hoặc tham chiếu bất biến còn được lưu. Báo cáo riêng độ biến thiên do model không tất định. Khi so sánh xu hướng, hệ thống MUST chỉ rõ thay đổi về cấu hình, thành phần mẫu, snapshot, chỉ mục, model hoặc thang đánh giá trước khi hiển thị chênh lệch.

## 8. Quy trình thử nghiệm và kiểm tra hồi quy

- FR-EVAL-42. Giữ G1–G4 (độ bao phủ kế hoạch, trích dẫn, ngân sách và cấu trúc cây) và H1–H3 (năng lực nghiệp vụ, use case và mức dùng token) làm chỉ số thử nghiệm. Báo cáo riêng theo thang đánh giá lịch sử. C là đúng, W là mâu thuẫn, V là mơ hồ hoặc không thể kiểm chứng. Đơn vị chấm là một câu, một dòng bảng hoặc một cạnh sơ đồ. Đếm riêng từng vị trí lặp và ghi riêng các nguyên nhân lỗi phân biệt. Hiển thị fact thiếu, nội dung bị xóa nhầm, văn bản bị đứt đoạn và mức dùng template bên cạnh C/W/V. Không bao giờ dùng các tỷ lệ này thay thế L1 đã hiệu chuẩn hay độ bao phủ được đo độc lập.

| Phương án | Code-first | GA check 41 | Mục đích |
|---|---|---|---|
| A | Off | Off | Mốc đối chứng sau khi áp dụng patch |
| B | On | Off | Ảnh hưởng của các phần do code sinh |
| C | Off | On | Ảnh hưởng của bước kiểm chứng đối với văn xuôi |
| D | On | On | Tác động kết hợp và chi phí |

1. Cố định cùng mã nguồn, đầu vào trích xuất, cấu hình phần cứng và model, phiên bản pack, ngôn ngữ, độ chi tiết, khóa trang được chọn, câu hỏi kiểm tra, bằng chứng và thang đánh giá. Dùng thư mục đầu ra riêng cho mỗi phương án. Trang bị thiếu vẫn nằm trong mẫu số khi tính độ bao phủ và chấm câu hỏi. So sánh B–A, C–A và D–B. Phiên bản gốc của vòng 15 là mốc lịch sử riêng.
2. Dùng fixture đơn hàng để kiểm thử hợp đồng tất định, tập con Umwelt-OS đã đánh giá để kiểm tra hồi quy và một snapshot chưa từng dùng cho mỗi preset thí điểm để nghiệm thu. Tách biệt dữ liệu tinh chỉnh và dữ liệu nghiệm thu. Chạy so sánh 16K/64K theo AC-26 của đặc tả chính trên cùng fixture.
3. Khi so sánh với model thật, sinh mới ít nhất ba lần cho mỗi phương án **(author's call)**. Ghi số đếm thô từng lần, trung vị và khoảng biến thiên, số lần trúng cache, thời gian thực tế, số token đầu vào và đầu ra thực dùng, số lỗi và lượt thử lại. Tách chi phí sinh wiki, kiểm chứng và đánh giá. Không tiết lộ phương án cho người đánh giá. Báo cáo cả chi tiết đúng bị mất và fact được khôi phục.
4. Chạy bộ kiểm tra trích dẫn ghim theo phiên bản nguồn và tách cache đã gộp theo profile. Số lần khớp định danh chính xác và trong phạm vi ±5 dòng là chỉ số chẩn đoán từ vựng. Số liệu lịch sử của slice19 và slice28 cùng CLI sau khi áp dụng patch nằm ở Phụ lục B.7 của đặc tả chính. Tài liệu này chưa khẳng định điểm chất lượng nào từ lần chạy model thật sau khi áp dụng patch.

## 9. Bản đồ tái sử dụng

| Thành phần | Quyết định | Trách nhiệm của sản phẩm |
|---|---|---|
| Phép kiểm tra SP, template câu hỏi và FA-EVAL-01..04 | REUSE | Gắn với khóa fact đã chốt, loại tài liệu của profile và ngôn ngữ tương ứng. |
| Phân tích trích dẫn, liên kết phần do code sinh và kiểm tra hợp lệ theo GA | CHANGE | Bảo toàn nguồn gốc và bằng chứng theo từng lần gọi trong quá trình hiển thị. Chấm độc lập bản cuối dự kiến công bố. |
| Công cụ thử nghiệm `understanding/evaluate.py` và `experiment-tools/check_citations.py` | CHANGE | Tái sử dụng kết quả kỳ vọng của fixture và cách chẩn đoán hồi quy. Thay việc truy cập bản checkout bằng hợp đồng snapshot của sản phẩm. |
| `verify.py` của GA | REUSE chỉ cho bước sinh wiki | Ghi riêng chi phí. Chính sách sửa giới hạn của bước này không thực hiện chức năng judge đã hiệu chuẩn. |
| Tìm kiếm trên phiên bản đã công bố, job, ACL, kho báo cáo và phản hồi | REUSE | Ghim phiên bản khi đọc và gắn kết quả đánh giá vào phiên bản bất biến. Khả năng sẵn có trong sản phẩm **(unverified)**. |
| Trích xuất nhận định, judge đã hiệu chuẩn, bộ chấm theo kiểu đáp án, rà soát L3 và tổng hợp nghiệm thu | NEW | Triển khai trong bộ đánh giá và chuỗi job hiện có. |

## 10. Kế hoạch bàn giao và kiểm thử nghiệm thu

| Giai đoạn | Bằng chứng hoàn thành |
|---|---|
| P1b | Manifest, L0, báo cáo bảo đảm an toàn khi công bố và kiểm tra quyền. AC-40 của đặc tả chính và AC-210..212. |
| P1d | Độ bao phủ Functional và các chỉ số Brief trên fixture đơn hàng. AC-213. |
| P2 | L1 đã hiệu chuẩn, L2, L3, phản hồi và quyết định nghiệm thu. AC-26 và AC-41..44 của đặc tả chính cùng AC-214..226. |

| ID | Giả định / Khi thực hiện / Kết quả mong đợi |
|---|---|
| AC-210 | Cho mười khóa endpoint đủ điều kiện, chín khóa được mô tả trong đúng loại trang. Khi một khóa xuất hiện hai lần còn khóa khác chỉ có trong chỉ mục, độ bao phủ phải là 9/10 và phải liệt kê khóa thiếu. |
| AC-211 | Cho một dòng do code sinh trích dẫn nguồn hợp lệ ngoài tập được phép của writer. Khi writer sao chép nhãn đó, dòng do code sinh được chấm riêng và trích dẫn của writer không được thừa hưởng căn cứ của dòng này. |
| AC-212 | Cho bộ trích xuất bị lỗi và không có fact. Khi L0 hoàn tất, độ bao phủ là null kèm lý do lỗi. Nếu bộ trích xuất chạy thành công nhưng không có fact nào áp dụng thì trả về not_applicable. |
| AC-213 | Cho một use case dạng command được gộp vào trang, một quy tắc chưa có trong danh mục và một vấn đề chưa xác định còn mở. Khi đánh giá functional@1, tính command đã liên kết, báo cáo quy tắc thiếu và kiểm tra vấn đề còn mở trên trang Open Questions. |
| AC-214 | Cho mười trang trong kế hoạch, trong đó bốn trang có mức quan trọng cao. Khi tỷ lệ lấy mẫu là 0.30, chọn cả bốn trang này và khi chạy lại phải thu được đúng các khóa đã chọn. |
| AC-215 | Cho một phiếu xác nhận có trích đoạn hợp lệ, phiếu thứ hai trích khoảng dòng khác và phiếu thứ ba không đưa ra kết luận. Khi tổng hợp phiếu, kết quả là không thể kiểm chứng. Lời gọi được graph xác nhận chính xác không cần phiếu từ judge. |
| AC-216 | Cho kết quả hiệu chuẩn TP=17, FP=3 và FN=2. Khi áp dụng ngưỡng mặc định, precision 0.85 cho phép kích hoạt hành động. Nếu thêm một dương tính giả hoặc prompt mới đang chờ hiệu chuẩn thì không gắn nhãn và không sinh lại. |
| AC-217 | Cho trang không đạt theo judge đã hiệu chuẩn và chức năng sửa đang bật. Khi lần thử lại vẫn không đạt ngưỡng chất lượng, giữ cả hai lần thử, chỉ chấm bản cuối một lần và không lên lịch sửa tiếp. |
| AC-218 | Cho bốn câu hỏi, ba câu đúng và một câu không tìm thấy kết quả. Khi chấm, độ chính xác là 0.75. Nếu bỏ trang duy nhất làm bằng chứng cho một câu đúng, điểm giảm xuống 0.50 với câu trả lời theo kịch bản. |
| AC-219 | Cho mã HTTP dự kiến 403 và câu trả lời 401. Khi phần còn lại của câu trả lời khớp văn bản, bộ chấm theo kiểu dữ liệu vẫn phải loại đáp án. Prompt trả lời chỉ chứa câu hỏi và tối đa năm mục. |
| AC-220 | Cho 20 golden fact, 14 được đề cập đầy đủ, ba một phần và ba bị thiếu. Khi chốt kết quả, recall là 0.70. Nếu một bằng chứng đã cũ thì bằng chứng nghiệm thu chưa đầy đủ. |
| AC-221 | Cho một phiên bản mới được công bố khi L2 đang chạy. Khi job có lease được thử lại, job phải tìm trên phiên bản gốc và ghi đúng một kết quả. Workspace khác không được đọc bằng chứng hoặc gửi đánh giá. |
| AC-222 | Cho ví dụ tính điểm tại §7.1. Khi đánh giá thí điểm, faithfulness trung bình đạt, tỷ lệ mâu thuẫn không đạt và quyết định tổng hợp là fail. Khi L2 bị tắt và mọi điều kiện khác đều đạt, quyết định là incomplete. |
| AC-223 | Cho một năng lực nghiệp vụ bị gắn cờ và một năng lực khác đã đo L2 đầy đủ với độ chính xác 1/3. Khi tạo Brief tiếp theo, cả hai chuyển sang trạng thái suy luận kèm mục chưa xác định. Quy tắc này không thay đổi năng lực không có câu hỏi và không bị gắn cờ. |

## 11. Rủi ro, quyết định và vấn đề còn mở

| Rủi ro | Biện pháp giảm thiểu |
|---|---|
| Fact và trang được sinh cùng mắc một lỗi trích xuất | Dùng bằng chứng chuẩn độc lập, repository dành riêng cho nghiệm thu và danh sách thiếu sót về độ bao phủ theo pack |
| Xóa nội dung khiến độ chính xác có vẻ cao hơn | Báo cáo fact bị thiếu, câu hỏi không trả lời được và nội dung bị xóa nhầm cùng với faithfulness |
| Judge yếu thiên lệch khi đánh giá nội dung do chính model đó viết | Bỏ phiếu không xem ngữ cảnh ngoài bằng chứng, hiệu chuẩn bằng biến thể sai, nêu rõ trạng thái tự đánh giá và để con người phân xử |
| Phép kiểm tra tốn kém âm thầm làm giảm cỡ mẫu | Chốt thành phần mẫu trước khi thực thi, công khai phần việc chưa hoàn tất và số token đã dùng |

| ID | Quyết định hoặc vấn đề còn mở |
|---|---|
| D-EVAL-1 | Giữ hai giai đoạn đánh giá và cơ chế ghép dữ liệu khi đọc của đặc tả chính. L3 có thể cập nhật phiên bản báo cáo sau khi công bố. |
| D-EVAL-2 | Dùng cách lấy mẫu tất định và so sánh theo kiểu dữ liệu. Giữ các ngưỡng nghiệm thu ban đầu. Chủ sản phẩm quyết định riêng về mục tiêu thử nghiệm bổ sung. |
| Q-EVAL-1 | Chọn repository thực tế dành riêng cho thí điểm và chỉ định người đánh giá theo Q-3 của đặc tả chính. Trước khi chọn xong, kết quả trên fixture chỉ là bằng chứng kiểm tra hồi quy. |
| Q-EVAL-2 | Xác nhận quyền của người đánh giá trong sản phẩm và thao tác rà soát tương đương. Mặc định chỉ cho phép người đánh giá được workspace cấp quyền, không cho sửa trực tiếp trang wiki. |
| Q-EVAL-3 | Xác nhận ngân sách judge khi triển khai vì các ước tính trong đặc tả chính khác nhau. Dùng mức nhỏ hơn giữa giới hạn cấu hình và ngân sách context thực tế, tối đa 200 token cho một kết luận. |

## 12. Phần để đội triển khai quyết định

Chọn chỉ mục PostgreSQL, cách gom lô cho worker, cách tuần tự hóa tệp kết quả và bố cục UI theo quy ước hiện có của sản phẩm. Bảo toàn mẫu số của các phép đo, đầu vào bất biến, phân quyền, xử lý lỗi, hiệu chuẩn và ý nghĩa của các trường trong báo cáo theo tài liệu này.

## 13. Bản đồ tham chiếu

| Tham chiếu | Nội dung quy định |
|---|---|
| SPEC-CWIKI-001 §§9–15, §16.3, §19, §20 | S9b/S11, FR-EVAL, FR-READ, cấu hình và API, lưu trữ cùng AC-26, AC-40..44 của đặc tả chính |
| SPEC-CWIKI-001-SP §2 | Phép kiểm tra của pack và template câu hỏi/đáp án đa ngôn ngữ |
| SPEC-CWIKI-001-GA §§8–10 và Phụ lục A | D-42, làm sạch nhận định, G1–G4, đơn vị đánh giá Developer Wiki |
| SPEC-CWIKI-001-FA §§3–6 và Phụ lục A | FA-BRF-41, FA-EVAL-01..04, H1–H3, đánh giá Functional Wiki |
| SPEC-CWIKI-001 Phụ lục B.1 và B.7 | Bản fork `7c196bd` cùng patch 19 tệp đã mô tả, phạm vi kiểm thử và quy trình kiểm tra lại trích dẫn có thể tái lập |

## Phụ lục A. Cách chẩn đoán một lượt sinh wiki

### A.1 Bảy chỉ số nghiệm thu cho chủ sản phẩm biết điều gì?

Giả sử wiki mô tả một dịch vụ quản lý công việc. Thao tác xem và cập nhật đều trả về “Task not found”. Chỉ thao tác cập nhật khóa dòng dữ liệu. Wiki có thể dẫn đúng một dòng mã có thật nhưng lại gán cơ chế khóa của thao tác cập nhật cho thao tác xem. Wiki cũng có thể mô tả đúng thao tác xem nhưng bỏ sót thao tác cập nhật. Vì vậy, bộ đánh giá đo riêng độ chính xác, mức độ đầy đủ và tính hữu ích.

Các số liệu dưới đây là **ví dụ giả lập** cho một repository, một profile và một snapshot. Chúng độc lập với các đợt đánh giá trước. Giả sử mọi lớp bắt buộc đã hoàn tất, kết quả hiệu chuẩn còn hiệu lực và tất cả phép kiểm tra độ bao phủ khác đều đạt.

| Câu hỏi | Cách tính | Kết quả theo §7.1 | Nơi cần kiểm tra trước |
|---|---|---|---|
| Người đọc có mở được nguồn tham chiếu không? | 100 lượt hợp lệ / 100 lượt trích dẫn cuối cùng | 100%, đạt | Việc ghim snapshot, chuẩn hóa đường dẫn và giới hạn khoảng dòng tính cả hai đầu |
| Writer hoặc bộ sinh có được cung cấp bằng chứng đã trích dẫn không? | 92 lượt có căn cứ / 100 lượt trích dẫn cuối cùng | 92%, đạt | Khoảng dòng được phép của lần gọi gốc và ID fact dùng để sinh nội dung |
| Tất cả nhóm bắt buộc đã được mô tả chưa? | 19/20 endpoint, 8/10 quy tắc | 95% và 80%, không đạt ở nhóm quy tắc | Hai khóa quy tắc còn thiếu và loại trang được giao mô tả chúng |
| Trung bình mỗi trang được chấm có bao nhiêu nội dung được bằng chứng xác nhận? | Trung bình điểm hai trang 9/10 và 4/5 | 85%, đạt | Các nhận định không thể kiểm chứng và bằng chứng còn thiếu trên từng trang |
| Bao nhiêu nhận định sai rõ ràng? | 1 mâu thuẫn / 15 nhận định | 6.67%, không đạt | Câu mô tả thao tác xem đã dùng nhầm cơ chế khóa của thao tác cập nhật |
| Người đọc có thể trả lời câu hỏi dựa vào wiki không? | 3 câu đúng / 4 câu được chọn | 75%, đạt | Câu truy vấn, thứ hạng anchor, prompt thực tế và đáp án theo kiểu dữ liệu |
| Wiki có bao quát hành vi đã biết từ nguồn độc lập không? | 14 fact được mô tả đầy đủ / 20 golden fact đã rà soát | 70%, đạt | Điều kiện thiếu và hành vi bị bỏ sót, kể cả fact bộ trích xuất không tìm ra |

Đợt thí điểm **không đạt** do độ bao phủ quy tắc và tỷ lệ nhận định mâu thuẫn. Repository vẫn đọc được và có cảnh báo về độ bao phủ. Trang đầu tiên trong §7.1 nhận nhãn cảnh báo dù faithfulness riêng của trang đạt 90%. Nếu L1 chưa hiệu chuẩn, số đếm của lớp này chỉ dùng để chẩn đoán. Kết quả đo độ bao phủ đã hoàn tất và không đạt vẫn quyết định kết quả nghiệm thu.

### A.2 Truy vết bằng chứng và gán đúng nguồn

Trong ví dụ này, gán cho mỗi thao tác một fact và một anchor riêng. Sản phẩm thực tế lưu khóa đầy đủ theo FR-READ-01. Các bản ghi rút gọn dưới đây minh họa cách ghép dữ liệu.

~~~json
{
  "snapshot": "fixture-v1",
  "claim": {"id": "c7", "anchor": "tasks/view", "operation": "view", "predicate": "row_lock", "value": true},
  "evidence": [
    {"id": "view.read", "operation": "view", "row_lock": false, "site": "tasks.py:12-18"},
    {"id": "update.read", "operation": "update", "row_lock": true, "site": "tasks.py:32-39"}
  ],
  "decision": {"verdict": "contradicted", "method": "code", "proof": ["view.read"]}
}
~~~

1. **L0.** Phân giải trích dẫn hiển thị và tra lại lần gọi writer hoặc liên kết dữ liệu đã sinh ra trích dẫn. Ngay cả khoảng dòng hợp lệ và được phép cũng chưa chứng minh thao tác đã khóa dữ liệu.
2. **L1.** Ghép theo snapshot, thao tác, vị trí có thể đi tới trong luồng thực thi và nguồn gốc toán hạng. Fixture xác nhận rõ thao tác đọc của `view` không khóa dòng. Nếu thiếu fact về khóa thì không đủ bằng chứng. Không được suy ra `false` từ thuộc tính bị thiếu hoặc lấy bằng chứng của thao tác cập nhật chỉ vì hai thông báo giống nhau. Xử lý các nhận định có thể kết luận bằng code trước khi yêu cầu judge bỏ phiếu.
3. **L2.** Chốt câu hỏi “Việc xem công việc có khóa dòng dữ liệu không?” và đáp án theo kiểu dữ liệu `false` lấy từ fact. Tìm câu hỏi trên chính phiên bản đã công bố đó. Chỉ đưa cho model câu hỏi và các mục wiki đã xếp hạng. Nếu trả lời `true` thì tính sai, kể cả khi model trích chính xác câu sai trong wiki.
4. **L3.** Người đánh giá đối chiếu luồng đọc và ghi với bằng chứng nguồn độc lập. Nếu bước trích xuất bỏ sót hoàn toàn thao tác xem không khóa, ghi nhận một golden fact bị thiếu và sửa bộ trích xuất. Các câu hỏi chỉ sinh từ fact đã trích xuất sẽ không phát hiện được thiếu sót này.

### A.3 Thuật toán điều phối tối thiểu

~~~text
admit(manifest):
    freeze eligible fact keys, applicable checks, expected probe answers and review set version
    freeze sample from the planned pages as soon as the plan is available

page_write(candidate):
    for attempt in [0, 1]:
        final = validate_and_optionally_verify(candidate)
        l0 = check_page(final, fact_bindings, allowed_by_call)
        l1 = score_if_selected(final, sample, calibration)
        store_attempt(final.hash, attempt, l0, l1)
        if attempt == 1 or not (repair_enabled and calibrated_failure(l1)): break
        candidate = regenerate_once(final, l1.contradictions)
        if candidate failed: retain_previous_valid_attempt_and_warning(); break
    select_final_valid_attempt_or_record_placeholder()

repo_evaluate(publication):
    assert publication matches manifest and selected page hashes
    for check in applicable_checks:
        eligible = frozen_keys[check]
        hits = eligible intersect visible_bound_keys(publication, check.doc_types)
        record(check, len(hits), len(eligible), sorted(eligible - hits), extractor_status)
    for probe in selected_probes:
        sections = search_wiki(publication, probe.question, k=5)
        answer = answer_once(probe.question, trim_to_budget(sections)) if sections else abstain
        record(probe.id, ranked_ids(sections), score_typed(answer, probe.expected))
    join_current_results_and_reviews()
    return fail if any_complete_metric_fails else incomplete if required_evidence_missing else pass
~~~

Vòng lặp minh họa luồng xử lý thành công. §§2–7 quy định việc hủy, trang giữ chỗ, bản không hợp lệ, phương án dự phòng khi sinh lại thất bại và điều kiện tính điểm. Bộ đánh giá có thể tạo cả số liệu chẩn đoán truy xuất và chẩn đoán câu trả lời từ một lần tìm kiếm và một lần gọi model trả lời. Giữ đáp án chuẩn trong tiến trình chấm điểm hoặc dữ liệu job, tách khỏi prompt trả lời.

### A.4 Phân biệt lỗi truy xuất với lỗi trả lời

FR-EVAL-43. Khi có nhãn liên quan được xác định độc lập, báo cáo các **chỉ số chẩn đoán** này cùng độ chính xác của câu trả lời **(author's call)**. Chúng không thay đổi FR-EVAL-05. Gọi `R` là tập ID mục có thể dùng làm bằng chứng, do người đánh giá hoặc quy trình truy vết bằng chứng độc lập chốt trước. Gọi `K` là danh sách năm ID mục phân biệt đầu tiên theo thứ hạng, định danh bằng khóa trang và anchor trong profile đã ghim. Loại trùng theo thứ hạng trong phạm vi năm kết quả trả về. Nếu một mục bị xóa, vẫn giữ ID của mục đó trong R. Chỉ loại câu hỏi không có nhãn liên quan khỏi các chỉ số truy xuất và hiển thị số câu có nhãn / số câu được chọn.

| Chỉ số cho từng câu có nhãn | Công thức | Ý nghĩa |
|---|---|---|
| Hit@5 | 1 nếu K và R có phần tử chung, nếu không là 0 | Có trả về ít nhất một mục liên quan không? |
| Recall@5 | Số ID phân biệt thuộc cả hai tập / số phần tử của R | Tìm được bao nhiêu mục dự kiến? |
| Reciprocal rank@5 | 1 / thứ hạng đầu tiên có liên quan, hoặc 0 nếu không tìm thấy | Mục liên quan đầu tiên đứng ở vị trí nào? |
| Bằng chứng được giữ lại | 1 nếu đoạn bằng chứng của một mục liên quan còn trong prompt sau khi cắt, nếu không là 0 | Model trả lời có thực sự nhìn thấy đoạn liên quan không? |

Lấy trung bình từng chỉ số trên các câu hỏi áp dụng. Trung bình nghịch đảo thứ hạng là MRR@5. Chỉ tính tỷ lệ giữ lại bằng chứng khi biết đoạn làm bằng chứng và báo cáo mẫu số riêng. Tìm kiếm thành công nhưng không có kết quả được tính điểm không đối với câu hỏi có nhãn. Sự cố vận hành khi tìm kiếm khiến phép đo chỉ hoàn tất một phần. Không suy ra mức độ liên quan từ chính đầu ra của model trả lời.

| Câu hỏi kiểm tra | Mục dự kiến | Năm kết quả đầu theo thứ tự | Hit | Recall | Nghịch đảo thứ hạng | Đáp án |
|---|---|---|---:|---:|---:|---|
| Khóa khi xem | A | B, A, C, D, E | 1 | 1 | 0.5 | Sai |
| Cập nhật và lỗi | B, F | B, C, D, E, G | 1 | 0.5 | 1 | Đúng |
| Xung đột khi xóa | H | A, B, C, D, E | 0 | 0 | 0 | Không trả lời |

Ví dụ giả lập riêng này cho kết quả Hit@5 = 2/3, Recall@5 = 0.50, MRR@5 = 0.50 và độ chính xác của câu trả lời = 1/3. Trả lời đúng câu thứ hai chưa chứng minh đã truy xuất đủ bằng chứng.

| Lỗi quan sát được | Việc chẩn đoán đầu tiên |
|---|---|
| Thiếu fact dự kiến trong kết quả trích xuất | Kiểm tra pack, tính đầy đủ của graph và bằng chứng chuẩn độc lập. |
| Có fact nhưng không có mục hiển thị liên kết tới fact | Kiểm tra kế hoạch trang, việc loại nội dung và loại tài liệu bắt buộc. |
| Có bằng chứng trên trang nhưng nằm ngoài năm kết quả đầu | Kiểm tra quá trình lập chỉ mục, bộ lọc quyền truy cập, ranh giới chunk và thứ hạng trên phiên bản đã ghim. |
| Đã truy xuất bằng chứng nhưng bị cắt | Kiểm tra cách đưa các mục vào context và phân bổ ngân sách trước khi đổi model. |
| Đã đưa bằng chứng vào prompt nhưng trả lời sai | Đối chiếu nhận định trong wiki với bằng chứng nguồn, sau đó kiểm tra prompt trả lời và bộ chấm theo kiểu dữ liệu. |
| Judge không đồng ý với bằng chứng đã xác nhận | Rà soát cách tách nhận định, vị trí trích đoạn và tập hiệu chuẩn trước khi hành động theo kết luận của judge. |

## Phụ lục B. Các phương án triển khai mã nguồn mở

### B.1 Tiêu chí lựa chọn và bằng chứng

GitHub API trả về số sao dưới đây vào ngày 2026-12-13. Mỗi repository được chọn đều có hơn 20,000 sao và giấy phép ở thư mục gốc đã được kiểm tra tại commit trong liên kết. Số sao thay đổi theo thời gian. Phiên bản giấy phép và tệp nguồn cụ thể được ghim riêng với thời điểm ghi nhận mức độ phổ biến. Danh sách này do tác giả đề xuất trên cơ sở kỹ thuật **(author's call)**. Hợp đồng nghiệm thu không bắt buộc dùng bất kỳ gói bên ngoài nào.

| Dự án và mã nguồn | Số sao | Giấy phép | Ứng dụng trong Code Wiki | Giới hạn |
|---|---:|---|---|---|
| [Promptfoo](https://github.com/promptfoo/promptfoo) · [Python assertion](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/src/assertions/python.ts) · [factuality handler](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/src/assertions/factuality.ts) | 28,305 | [MIT](https://github.com/promptfoo/promptfoo/blob/90f7cfeac6816e184c3b66635ec683d8506d10dd/LICENSE) | Công cụ tùy chọn để chạy hồi quy ngoại tuyến cho bốn phương án, gọi các kiểm tra Python đáng tin cậy trên đầu ra của fixture | Bộ xử lý factuality chung giao việc chấm điểm cho LLM. Điểm này không thay thế được hợp đồng L1 đã hiệu chuẩn. |
| [LlamaIndex](https://github.com/run-llama/llama_index) · [retrieval metrics](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/llama-index-core/llama_index/core/evaluation/retrieval/metrics.py) · [faithfulness evaluator](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/llama-index-core/llama_index/core/evaluation/faithfulness.py) | 53,243 | [MIT](https://github.com/run-llama/llama_index/blob/abf5e30743f8c2c46fce69c9a935091e10423fb9/LICENSE) | Tham khảo cách tính tỷ lệ tìm thấy dạng nhị phân, nghịch đảo thứ hạng của kết quả liên quan đầu tiên và recall. Chỉ dùng adapter nếu đã cài thư viện. | Xử lý tường minh trường hợp truy xuất không có kết quả. Prompt YES/NO mặc định của bộ đánh giá faithfulness có thể chấp nhận bằng chứng chỉ xác nhận một phần. Nó thiếu ba loại kết luận bắt buộc và bước kiểm tra trích đoạn chính xác. |
| [LangChain](https://github.com/langchain-ai/langchain) · [Pydantic output parser](https://github.com/langchain-ai/langchain/blob/628c4a870e6ce51826bd784930ba6d3ec50542c2/libs/core/langchain_core/output_parsers/pydantic.py) | 150,722 | [MIT](https://github.com/langchain-ai/langchain/blob/628c4a870e6ce51826bd784930ba6d3ec50542c2/LICENSE) | Adapter tùy chọn để phân tích nhận định và phiếu có cấu trúc trong hệ thống đã dùng LangChain | Bộ phân tích kiểm tra cấu trúc. Code Wiki vẫn phụ trách đối chiếu trích đoạn, gắn snapshot, đếm phiếu và xác định điều kiện áp dụng ngưỡng. |

### B.2 Thứ tự triển khai khuyến nghị

1. **Trong sản phẩm.** Giữ bộ đánh giá trong các worker hiện có. Dùng phép toán tập hợp trên khóa fact cho L0, kiểm tra schema nghiêm ngặt và tổng hợp phiếu bằng thuật toán tất định cho L1, API tìm kiếm hiện có và công thức tại Phụ lục A.4 cho L2, kho rà soát có phân quyền cho L3. Triển khai trực tiếp giúp tránh thêm một model gateway hoặc tạo chỉ mục tìm kiếm trùng lặp.
2. **So sánh ngoại tuyến.** Bắt đầu với bộ chạy fixture và bộ kiểm tra trích dẫn đã ghim phiên bản hiện có. Chỉ bổ sung Promptfoo nếu đội cần công cụ so sánh dùng chung. Chuẩn bị một ca kiểm thử đáng tin cậy cho mỗi tổ hợp snapshot, profile, phương án và seed. Chạy adapter đã phê duyệt, phân tích kết quả đã che dữ liệu, kiểm tra số đếm và lý do thất bại dự kiến, rồi lưu manifest cùng đầu ra. Nếu benchmark cố thực thi chỉ dẫn hoặc mã kiểm tra lấy từ nội dung repository, phải dừng với lỗi trước khi thực thi.
3. **Kiểm tra trước khi áp dụng.** Trước khi cài đặt, xác minh phiên bản gói cụ thể, điều khoản của gói con, giấy phép của các phụ thuộc gián tiếp, môi trường chạy được hỗ trợ và kết quả rà soát bảo mật. Giữ thông báo MIT khi phân phối lại mã. Tắt chia sẻ ra ngoài, telemetry và các lượt gọi provider chưa được phê duyệt. Chỉ dùng fixture giả lập hoặc tệp kết quả đã che dữ liệu và được phê duyệt. Trong phạm vi đặc tả này chưa cài đặt hay đo hiệu năng bất kỳ giải pháp bên thứ ba nào.

### B.3 Kiểm thử nghiệm thu bổ sung

| ID | Giả định / Khi thực hiện / Kết quả mong đợi |
|---|---|
| AC-224 | Cho ba câu hỏi có nhãn ở A.4. Khi bộ đánh giá chấm kết quả truy xuất và câu trả lời theo kiểu dữ liệu, phải thu được Hit@5 = 2/3, Recall@5 = 0.50, MRR@5 = 0.50 và độ chính xác = 1/3. Việc lặp lại B trong kết quả thứ hai không được làm tăng recall. |
| AC-225 | Cho câu hỏi thứ tư không có nhãn và có đáp án đúng hợp lệ. Khi tổng hợp, mẫu số của các chỉ số truy xuất vẫn là ba và độ chính xác trở thành 2/4. Nếu đoạn bằng chứng đã biết bị cắt khỏi một kết quả khớp, chỉ số hit vẫn là một và tỷ lệ giữ bằng chứng bằng không. |
| AC-226 | Cho fixture xem và cập nhật ở A.2. Khi bỏ giá trị tường minh cho biết thao tác xem có khóa hay không, việc thiếu giá trị tự nó không chứng minh mâu thuẫn. Thao tác cập nhật có khóa riêng biệt không thể làm bằng chứng cho nhận định rằng thao tác xem cũng khóa. |
