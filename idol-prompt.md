12 prompt cực ngon từ kỹ sư Grok giúp anh em trị mấy con AI Agent hay tự ý sửa code, đốt token và báo hoàn thành ảo!
Lauren Tan, Principal Engineer tại Grok Bot, đã có một buổi livestream kéo dài 4,5 giờ, chia sẻ cách sử dụng AI Agents để xây dựng một tựa game từ con số 0.
Điều đáng học hỏi trong buổi livestream này không phải là AI viết được bao nhiêu dòng code, mà là cách một kỹ sư giàu kinh nghiệm điều phối nhiều Agent, quản lý context, tiết kiệm token, xử lý bug và kiểm soát chất lượng sản phẩm.
Từ buổi livestream và những ghi chú được tổng hợp, dưới đây là 12 kỹ thuật được chuyển thành các prompt tiếng Anh để anh em có thể áp dụng trực tiếp khi làm việc với Claude Code, Codex, Cursor hay các AI Coding Agent khác.
1. Đặt tên và phân chia vai trò cho từng Agent
Đừng bắt một Agent vừa làm kiến trúc sư, vừa viết code, vừa thiết kế giao diện, vừa kiểm thử rồi tự đánh giá sản phẩm của chính mình. Hãy phân chia chuyên môn và trách nhiệm rõ ràng như một đội ngũ kỹ thuật thực thụ.
Prompt:
“Assign each agent a unique name, role, responsibilities, and area of expertise. Delegate tasks to the most suitable agent based on its specialization.”
2. Bắt AI xác nhận lại yêu cầu trước khi viết code
Một trong những cách đốt token nhanh nhất là để AI hiểu sai yêu cầu, hì hục triển khai rồi cuối cùng phải đập đi làm lại.
Prompt:
“Before starting, restate my requirements in your own words. Identify ambiguities, assumptions, and constraints. Ask for clarification if necessary before implementation.”
3. Không biết thuật ngữ kỹ thuật? Để AI tìm giúp
Nhiều khi anh em biết chính xác mình muốn sản phẩm trông như thế nào, hoạt động ra sao, nhưng lại không biết thuật ngữ chuyên ngành để mô tả. Thay vì cố nghĩ prompt phức tạp, hãy để AI chuyển ý tưởng thành yêu cầu kỹ thuật.
Prompt:
“Based on my description, identify the relevant technical terminology, concepts, and implementation patterns. Translate my desired outcome into precise technical requirements.”
4. Đừng thấy bug là lập tức bảo AI sửa
Đây là cái bẫy rất nhiều anh em làm Vibe Coding gặp phải. AI sửa lỗi A, sinh ra lỗi B, tiếp tục sửa lỗi B rồi làm hỏng luôn tính năng C.
Hãy yêu cầu nó tìm nguyên nhân gốc rễ trước khi động vào code.
Prompt:
“Do not modify anything yet. Explain why you chose this approach, what assumptions you made, its limitations, and possible alternatives. Identify the root cause before proposing changes.”
5. Cho nhiều Agent nghiên cứu cùng một vấn đề
Khi gặp một bài toán kỹ thuật khó, đừng vội tin rằng phương án đầu tiên AI đưa ra là tốt nhất. Hãy để nhiều Agent nghiên cứu độc lập, sau đó so sánh ưu nhược điểm của từng giải pháp.
Prompt:
“Have multiple agents independently research different solutions. Compare their trade-offs, performance, complexity, and compatibility with our existing tech stack. Recommend the most suitable solution and sensible defaults.”
6. Đừng bật Max Mode cho mọi nhiệm vụ
Sửa màu một cái button mà cũng bật mức reasoning cao nhất thì hơi phí token. Fb Hỏi Dân It Offical. Hãy dành ngân sách suy luận cho những công việc thực sự phức tạp như thiết kế kiến trúc, bảo mật hay debugging.
Prompt:
“Assess the complexity of each task. Use minimal reasoning for straightforward changes and deeper reasoning for architecture, security, critical decisions, and complex debugging.”
7. Sử dụng Agent Swarm đúng thời điểm
Có 10 Agent không đồng nghĩa với làm việc nhanh gấp 10 lần. Nếu các Agent cùng sửa một file hoặc phải liên tục chờ kết quả của nhau, chi phí điều phối có thể lớn hơn lợi ích mang lại.
Prompt:
“Analyze task dependencies before execution. Parallelize independent tasks across agents and execute dependent tasks sequentially. Minimize coordination overhead and unnecessary token consumption.”
8. Để AI đánh giá ngược lại cách bạn giao việc
Thay vì chỉ chê AI làm việc chưa tốt, hãy thử hỏi nó xem chính cách bạn mô tả yêu cầu, phân chia nhiệm vụ và đưa ra phản hồi đang có vấn đề gì.
Prompt:
“Conduct an honest retrospective of our collaboration. Identify what worked, what failed, and how I can improve my requirements, communication, task delegation, and feedback. Provide actionable recommendations.”
9. Calm Rage Prompting: Bình tĩnh khi AI sửa mãi không xong
Anh em nào từng mất cả buổi tối để bảo AI sửa một cái bug, cuối cùng muốn đập luôn bàn phím chắc sẽ hiểu kỹ thuật này. 😂
Thay vì nổi nóng, hãy yêu cầu AI giải thích tại sao những lần sửa trước thất bại, giới hạn phạm vi thay đổi và kiểm chứng lại kết quả.
Prompt:
“This issue has occurred repeatedly. Explain why previous attempts failed. Fix only the specified problem, preserve all unaffected functionality, and avoid unrelated changes. Verify the solution against the original requirements before reporting completion.”
Nếu vẫn tiếp tục đi sai hướng, có thể bàn giao vấn đề cho một Agent khác để có góc nhìn mới.
10. Tạo hẳn một nút Feedback trong ứng dụng để debug
Đây là một ý tưởng khá hay. Thay vì mỗi lần gặp bug lại phải chụp ảnh màn hình, copy console log rồi giải thích một tràng cho AI, hãy xây dựng một nút feedback dành riêng cho môi trường development.
Khi bấm nút, ứng dụng sẽ thu thập thông tin cần thiết để Agent có đủ context xử lý lỗi.
Prompt:
“Implement a development-only feedback button that captures the current screenshot, application state, console logs, and recent user actions. Redact sensitive information and generate a structured bug report with reproduction steps.”
11. Bắt AI tự sử dụng sản phẩm do nó tạo ra
AI báo build thành công không có nghĩa là ứng dụng đã hoạt động đúng. Hãy cho Agent sử dụng Browser Use hoặc Computer Use để trực tiếp thao tác, kiểm thử và trải nghiệm sản phẩm như một người dùng thật.
Prompt:
“Use Browser Use or Computer Use to interact with the application as a real user. Test critical user journeys, identify bugs and usability issues, implement fixes, and repeat the same workflows to verify the results.”
12. Tạo tài liệu bàn giao trước khi kết thúc phiên làm việc
Một trong những vấn đề khó chịu nhất khi làm dự án dài hạn với AI là mở session mới, Agent gần như quên sạch những gì đã làm ở session trước.
Hãy yêu cầu AI ghi lại tiến độ, kiến trúc, quyết định kỹ thuật, những giải pháp đã thử và công việc cần tiếp tục.
Prompt:
“Create a comprehensive handoff document covering current progress, architecture, key technical decisions, modified files, attempted solutions, unresolved issues, and prioritized next steps. Ensure a new agent can resume development without losing context.”
Nhìn lại cả 12 kỹ thuật, anh em sẽ thấy chúng không đơn thuần là những mẹo viết prompt.
Đó là sự kết hợp giữa Prompt Engineering (kỹ thuật ra lệnh), Context Engineering (quản lý ngữ cảnh), Agent Orchestration (điều phối Agent) và Quality Assurance (kiểm soát chất lượng).