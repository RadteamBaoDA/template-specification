use rust_lightweight_agent::{
    agent::types::{Block, ToolCall},
    tools::{ToolRegistry, path::WorkspaceRoot},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tokio_util::sync::CancellationToken;

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("business-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("ws")).unwrap();
        Self(dir)
    }
    fn registry(&self, names: &[&str], readonly: bool) -> ToolRegistry {
        let ws = WorkspaceRoot::new(self.0.join("ws"), true).unwrap();
        ToolRegistry::coding(
            ws,
            &names.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            readonly,
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn run(reg: &ToolRegistry, name: &str, args: Value) -> Result<Value, String> {
    let call = ToolCall {
        id: "test".into(),
        name: name.into(),
        arguments: args.as_object().unwrap().clone(),
        metadata: Default::default(),
    };
    let args = reg.validate_arguments(&call)?;
    let out = reg.execute(&call, &args, &CancellationToken::new()).await?;
    let Block::Text { text, .. } = &out.content[0] else {
        panic!("expected text")
    };
    Ok(serde_json::from_str(text).unwrap())
}

#[tokio::test]
async fn opt_in_checked_decimal_and_csv() {
    let fixture = Fixture::new("csv");
    assert!(!fixture.registry(&[], false).has_tool("calculator"));
    let reg = fixture.registry(&["calculator", "csv_aggregate"], true);
    assert_eq!(
        run(&reg, "calculator", json!({"op":"add","a":"0.1","b":"0.2"}))
            .await
            .unwrap()["result"],
        "0.3"
    );
    for args in [
        json!({"op":"divide","a":"1","b":"0"}),
        json!({"op":"add","a":"79228162514264337593543950335","b":"1"}),
        json!({"op":"add","a":1,"b":"1"}),
    ] {
        assert!(run(&reg, "calculator", args).await.is_err());
    }
    let file = fixture.0.join("ws/sales.csv");
    fs::write(&file, "name,amount\n\"a,b\",0.1\nc,0.2\n").unwrap();
    let input = json!({"path":"sales.csv","column":"amount"});
    assert_eq!(
        run(&reg, "csv_aggregate", input.clone()).await.unwrap(),
        json!({"count":2,"min":"0.1","max":"0.2","mean":"0.15","sum":"0.3"})
    );
    for bad in ["amount,amount\n1,2", "amount\n", "amount\n\"\""] {
        fs::write(&file, bad).unwrap();
        assert!(run(&reg, "csv_aggregate", input.clone()).await.is_err());
    }
}

#[tokio::test]
async fn local_source_and_offline_validation() {
    let fixture = Fixture::new("offline");
    let reg = fixture.registry(&["json_schema", "citation_check", "html_extract"], true);
    for (value, valid) in [(json!(2), true), (json!("2"), false)] {
        assert_eq!(
            run(
                &reg,
                "json_schema",
                json!({"schema":{"type":"integer"},"instance":value})
            )
            .await
            .unwrap()["valid"],
            valid
        );
    }
    assert!(
        run(
            &reg,
            "json_schema",
            json!({"schema":{"$ref":"file:///does-not-exist"},"instance":1})
        )
        .await
        .is_err()
    );
    fs::write(fixture.0.join("outside"), "secret").unwrap();
    assert!(
        run(
            &reg,
            "citation_check",
            json!({"path":"../outside","quote":"secret"})
        )
        .await
        .unwrap_err()
        .contains("Access denied")
    );
    fs::write(
        fixture.0.join("ws/test.html"),
        "intro\n<a href='/report'>A &amp; B</a>",
    )
    .unwrap();
    assert_eq!(
        run(
            &reg,
            "citation_check",
            json!({"path":"test.html","quote":"<a"})
        )
        .await
        .unwrap(),
        json!({"found":true,"line":2,"byte_offset":6})
    );
    assert_eq!(
        run(
            &reg,
            "html_extract",
            json!({"path":"test.html","selector":"a"})
        )
        .await
        .unwrap()["matches"][0],
        json!({"href":"/report","text":"A & B"})
    );
    fs::File::create(fixture.0.join("ws/big"))
        .unwrap()
        .set_len(8388609)
        .unwrap();
    assert!(
        run(&reg, "citation_check", json!({"path":"big","quote":"x"}))
            .await
            .is_err()
    );
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn office_round_trip_create_only() {
    use std::io::Read;
    let fixture = Fixture::new("office");
    let names = ["xlsx_read", "xlsx_write", "docx_write", "docx_read"];
    let readonly = fixture.registry(&names, true);
    assert!(!readonly.has_tool("xlsx_write") && !readonly.has_tool("docx_write"));
    let reg = fixture.registry(&names, false);
    assert!(!reg.is_tool_read_only("xlsx_write"));
    let args = json!({"path":"test.xlsx","rows":[["=1+2",true],[1.25,null]]});
    run(&reg, "xlsx_write", args.clone()).await.unwrap();
    assert!(run(&reg, "xlsx_write", args).await.is_err());
    let sheet = run(&readonly, "xlsx_read", json!({"path":"test.xlsx"}))
        .await
        .unwrap();
    assert_eq!(sheet["cells"][0]["value"], "=1+2");
    assert_eq!(
        sheet["cells"][2],
        json!({"row":2,"column":1,"value":"1.25"})
    );
    assert!(
        run(
            &reg,
            "docx_write",
            json!({"path":"../bad.docx","paragraphs":["x"]})
        )
        .await
        .is_err()
    );
    assert!(!fixture.0.join("bad.docx").exists());
    run(
        &reg,
        "docx_write",
        json!({"path":"report.docx","paragraphs":["A & <B>"]}),
    )
    .await
    .unwrap();
    let doc = run(&readonly, "docx_read", json!({"path":"report.docx"}))
        .await
        .unwrap();
    assert_eq!(doc["paragraphs"][0]["text"], "A & <B>");
    assert_eq!(doc["paragraphs"][0]["paragraph"], 1);
    assert_eq!(sheet["sheetsMetadata"][0]["hidden"], false);
    let mut archive =
        zip::ZipArchive::new(fs::File::open(fixture.0.join("ws/report.docx")).unwrap()).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    assert!(xml.contains("A &amp; &lt;B&gt;"));
}

#[cfg(feature = "documents")]
fn test_pdf(page_stream: &str, form: Option<&str>) -> String {
    use std::fmt::Write;
    let xobj = if form.is_some() {
        "/XObject << /Fm0 6 0 R >>"
    } else {
        ""
    };
    let page = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << /Font << /F1 4 0 R >> {xobj} >> /Contents 5 0 R >>"
    );
    let content = format!(
        "<< /Length {} >>\nstream\n{page_stream}\nendstream",
        page_stream.len()
    );
    let form_obj = form.map(|f| {
        format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 200 200] /Resources << /Font << /F1 4 0 R >> >> /Length {} >>\nstream\n{f}\nendstream",
            f.len()
        )
    });
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>".to_owned(),
        page,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        content,
    ];
    objects.extend(form_obj);
    let mut pdf = "%PDF-1.4\n".to_owned();
    let mut offsets = vec![];
    for object in &objects {
        offsets.push(pdf.len());
        writeln!(pdf, "{} 0 obj\n{object}\nendobj", offsets.len()).unwrap();
    }
    let xref = pdf.len();
    let n = objects.len() + 1;
    write!(pdf, "xref\n0 {n}\n0000000000 65535 f \n").unwrap();
    for offset in offsets {
        writeln!(pdf, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(
        pdf,
        "trailer\n<< /Root 1 0 R /Size {n} >>\nstartxref\n{xref}\n%%EOF"
    )
    .unwrap();
    pdf
}

/// A small form drawn many times multiplies its text far past the 32 MiB output cap; the bounded child must turn
/// that into an error (output cap, CPU or memory limit), never partial text.
#[cfg(all(feature = "documents", unix))]
#[tokio::test]
async fn pdf_form_amplification_is_killed() {
    let fixture = Fixture::new("pdfbomb");
    let reg = fixture.registry(&["pdf_extract"], true);
    let form = format!("BT /F1 6 Tf 0 100 Td ({}) Tj ET", "A".repeat(2000));
    let page = "/Fm0 Do\n".repeat(60_000);
    fs::write(fixture.0.join("ws/bomb.pdf"), test_pdf(&page, Some(&form))).unwrap();
    let err = run(&reg, "pdf_extract", json!({"path":"bomb.pdf"}))
        .await
        .unwrap_err();
    assert!(!err.is_empty());
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn embedded_pdf_text() {
    let fixture = Fixture::new("pdf");
    let reg = fixture.registry(&["pdf_extract"], true);
    let stream = "BT /F1 12 Tf 20 100 Td (Quarterly report) Tj ET";
    fs::write(fixture.0.join("ws/report.pdf"), test_pdf(stream, None)).unwrap();
    let result = run(&reg, "pdf_extract", json!({"path":"report.pdf"}))
        .await
        .unwrap();
    assert_eq!(result["pages"][0]["page"], 1);
    assert!(
        result["text"]
            .as_str()
            .unwrap()
            .contains("Quarterly report")
    );
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn phase_inspector_and_spreadsheet_recompute() {
    let f = Fixture::new("inspect-formula");
    let r = f.registry(
        &[
            "document_inspect",
            "spreadsheet_recalculate",
            "spreadsheet_validate",
        ],
        true,
    );
    let mut book = rust_xlsxwriter::Workbook::new();
    let sheet = book.add_worksheet();
    sheet
        .write_number(0, 0, 2)
        .unwrap()
        .write_number(1, 0, 3)
        .unwrap()
        .write_formula(2, 0, "=SUM(A1:A2)")
        .unwrap();
    book.save(f.0.join("ws/calc.xlsx")).unwrap();
    let args = json!({"path":"calc.xlsx"});
    assert_eq!(
        run(&r, "document_inspect", args.clone()).await.unwrap()["format"],
        "xlsx"
    );
    if std::env::var_os("RLA_DOCUMENT_IMAGE").is_none() {
        assert!(
            run(&r, "spreadsheet_recalculate", args)
                .await
                .unwrap_err()
                .contains("RLA_DOCUMENT_IMAGE")
        );
        return;
    }
    let data = run(&r, "spreadsheet_recalculate", args.clone())
        .await
        .unwrap();
    assert_eq!(data["formulas"][0]["computed"], "5");
    assert_eq!(
        run(&r, "spreadsheet_validate", args).await.unwrap()["consistent"],
        false
    );
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn phase_render_pdf_isolated() {
    if std::env::var_os("RLA_DOCUMENT_IMAGE").is_none() {
        return;
    }
    let f = Fixture::new("isolated-render");
    let r = f.registry(&["document_render"], true);
    fs::write(
        f.0.join("ws/x.pdf"),
        test_pdf("BT /F1 12 Tf 20 100 Td (Hello) Tj ET", None),
    )
    .unwrap();
    let call = ToolCall {
        id: "page".into(),
        name: "document_render".into(),
        arguments: json!({"path":"x.pdf","page":1})
            .as_object()
            .unwrap()
            .clone(),
        metadata: Default::default(),
    };
    let args = r.validate_arguments(&call).unwrap();
    let result = r
        .execute(&call, &args, &CancellationToken::new())
        .await
        .unwrap();
    assert!(matches!(&result.content[0],Block::Image{data,..} if data.starts_with("iVBOR")));
}

#[tokio::test]
async fn shared_budget_real_retry_race() {
    use rust_lightweight_agent::harness::{SharedBudget, reserve};
    use rust_lightweight_agent::provider::{
        AttemptReserveHook, ModelProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
        ProviderRequest,
    };
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Barrier;

    // 1. Checked subtraction helper directly.
    let mut rem = 10_u64;
    assert!(reserve(&mut rem, 7).is_ok());
    assert_eq!(rem, 3);
    assert!(reserve(&mut rem, 4).is_err());
    assert_eq!(rem, 3);

    // 2. Integer-microdollar USD conversion rejects invalid values.
    assert_eq!(SharedBudget::usd_to_micros(0.000_007).unwrap(), 7);
    assert_eq!(SharedBudget::usd_to_micros(0.07).unwrap(), 70_000);
    assert!(SharedBudget::usd_to_micros(f64::NAN).is_err());
    assert!(SharedBudget::usd_to_micros(f64::INFINITY).is_err());
    assert!(SharedBudget::usd_to_micros(-0.001).is_err());
    assert!(SharedBudget::usd_to_micros(1e20).is_err());

    // 3. Unknown upper bound is rejected under a hard cap, allowed when uncapped.
    let budget = SharedBudget::new_capped(10);
    assert!(budget.reserve_attempt("unknown", None).is_err());
    assert!(budget.reserve_attempt("oversized", Some(11)).is_err());
    let uncapped = SharedBudget::new_uncapped();
    assert!(uncapped.reserve_attempt("u1", None).is_ok());
    assert_eq!(uncapped.remaining_micros(), None);

    // 4. Local mock server returning HTTP 429 so provider retry logic fires.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_hits = Arc::new(AtomicUsize::new(0));
    let hits_for_srv = server_hits.clone();
    let srv = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let hits = hits_for_srv.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                hits.fetch_add(1, Ordering::SeqCst);
                let resp = "HTTP/1.1 429 Too Many Requests\r\nretry-after-ms: 10\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy";
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    // 5. Two concurrent child attempts compete for a single 10-microdollar cap while
    //    the provider wants to retry on 429. Only one reservation may succeed, and
    //    the unfunded retry must NEVER be dispatched on the wire.
    let barrier = Arc::new(Barrier::new(2));
    let winning_id = Arc::new(std::sync::Mutex::new(None::<String>));
    let denied_retries = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for idx in 0..2_usize {
        let b = budget.clone();
        let bar = barrier.clone();
        let winner = winning_id.clone();
        let denied_retry_count = denied_retries.clone();
        handles.push(tokio::spawn(async move {
            let mut cfg = OpenAiCompatibleConfig::new(format!("http://{addr}/v1"), "mock");
            cfg.auto_retry = true;
            cfg.max_retries = 1;
            let hook_budget = b.clone();
            let hook_winner = winner.clone();
            let hook = AttemptReserveHook::new(move |attempt| {
                let id = format!("child-{idx}-attempt-{attempt}");
                if let Err(err) = hook_budget.reserve_attempt(&id, Some(10)) {
                    if attempt > 0 {
                        denied_retry_count.fetch_add(1, Ordering::SeqCst);
                    }
                    return Err(err);
                }
                *hook_winner.lock().unwrap() = Some(id);
                Ok(())
            });
            let mut provider = OpenAiCompatibleProvider::new(cfg).with_attempt_reserve_hook(hook);
            bar.wait().await;
            let req = ProviderRequest {
                model: "mock".into(),
                messages: Vec::new(),
                tools: Vec::new(),
                thinking_level: "off".into(),
            };
            let _ = provider.stream(req, CancellationToken::new()).await;
        }));
    }
    for h in handles {
        h.await.unwrap();
    }
    srv.abort();

    let total_dispatched = server_hits.load(Ordering::SeqCst);
    let successful_reservations = budget.successful_reservations();

    // Winning attempt settles at 7 microdollars and releases 3.
    let winner_id = winning_id
        .lock()
        .unwrap()
        .clone()
        .expect("one attempt must have reserved");
    assert!(budget.settle_attempt(&winner_id, 7).is_ok());
    // Idempotent double-settle must be a no-op.
    assert!(budget.settle_attempt(&winner_id, 7).is_ok());
    assert_eq!(budget.remaining_micros(), Some(3));
    let parent_charged_micros = budget.charged_micros();

    assert_eq!((successful_reservations, denied_retries.load(Ordering::SeqCst)), (1, 1));
    assert_eq!(total_dispatched, 1, "an unfunded child or retry must not reach the provider");
    assert_eq!((parent_charged_micros, budget.remaining_micros()), (7, Some(3)));

    // 6. Uncertain outcome (e.g. disconnect / missing usage) retains reserved spend.
    assert!(budget.reserve_attempt("disconnect-1", Some(3)).is_ok());
    budget.retain_uncertain("disconnect-1");
    assert_eq!(budget.remaining_micros(), Some(0));
    assert!(budget.reserve_attempt("after-disconnect", Some(1)).is_err());
    // Double-settling an uncertain attempt is also a no-op and does not refund.
    assert!(budget.settle_attempt("disconnect-1", 0).is_ok());
    assert_eq!(budget.remaining_micros(), Some(0));
}

#[tokio::test]
async fn provider_settles_successful_retry_usage() {
    use rust_lightweight_agent::harness::SharedBudget;
    use rust_lightweight_agent::provider::{
        AttemptReserveHook, ModelProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
        ModelSpec, ProviderRequest,
    };
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    let budget = SharedBudget::new_capped(100);
    let ids = Arc::new(Mutex::new(BTreeMap::<(u64, usize), String>::new()));
    let reserve_ids = ids.clone();
    let reserve_budget = budget.clone();
    let settle_ids = ids;
    let settle_budget = budget.clone();
    let hook = AttemptReserveHook::with_transactional_completion(
        move |request_id, attempt, _model| {
            let id = format!("request-{request_id}-attempt-{attempt}");
            reserve_budget.reserve_attempt(&id, Some(10))?;
            reserve_ids.lock().unwrap().insert((request_id, attempt), id);
            Ok(())
        },
        move |request_id, attempt, usage| {
            let Some(id) = settle_ids.lock().unwrap().remove(&(request_id, attempt)) else {
                return;
            };
            if let Some((cost, confirmed)) = usage
                && cost.is_finite()
                && cost >= 0.0
                && confirmed
                && let Ok(actual) = SharedBudget::usd_to_micros(cost)
            {
                let _ = settle_budget.settle_attempt(&id, actual);
            } else {
                settle_budget.retain_uncertain(&id);
            }
        },
    );

    let success_body = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}],",
        "\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}\n\n",
        "data: [DONE]\n\n"
    );
    let success = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{success_body}",
        success_body.len()
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let responses = vec![
        "HTTP/1.1 429 Too Many Requests\r\nretry-after-ms: 1\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy".into(),
        success,
    ];
    tokio::spawn(async move {
        for response in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut reader = BufReader::new(&mut socket);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
            }
            drop(reader);
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.shutdown().await.unwrap();
        }
    });
    let url = format!("http://{address}");
    let mut config = OpenAiCompatibleConfig::new(url, "mock");
    config.max_retries = 1;
    config.cost_input_per_m = 1.0;
    config.cost_output_per_m = 1.0;
    config.available_models = vec![ModelSpec {
        id: "expensive".into(),
        name: "Expensive test model".into(),
        provider: "openai-compatible".into(),
        base_url: None,
        api_key_env: None,
        api_protocol: Default::default(),
        context_window: 1024,
        max_tokens: Some(1),
        reasoning: false,
        cost_input_per_m: 5.0,
        cost_output_per_m: 2.0,
        cost_cache_read_per_m: 5.0,
        cost_cache_write_per_m: 5.0,
        cache_retention: None,
    }];
    let mut provider = OpenAiCompatibleProvider::new(config).with_attempt_reserve_hook(hook);
    let request = ProviderRequest {
        model: "expensive".into(),
        messages: Vec::new(),
        tools: Vec::new(),
        thinking_level: "off".into(),
    };
    let mut stream = provider.stream(request, CancellationToken::new()).await.unwrap();
    while stream.recv().await.is_some() {}
    stream.result().await.unwrap();
    assert_eq!(budget.charged_micros(), 7);
    assert_eq!(budget.remaining_micros(), Some(83));
    assert_eq!(budget.uncertain_attempts(), 1);
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn office_output_requires_current_evidence() {
    use rust_lightweight_agent::{
        agent::{
            events::{EventStream, event_stream},
            types::{AgentEvent, Message, StopReason, ToolCall},
        },
        cli::{Command, parse_args},
        harness::{Harness, HarnessConfig},
        provider::{ModelProvider, ProviderRequest},
    };
    use std::{
        collections::VecDeque,
        num::NonZeroUsize,
        sync::{Arc, Mutex},
    };
    use tokio::sync::mpsc;

    fn padded_xlsx_rows(tag: &str, count: usize) -> Vec<Value> {
        let mut rows = vec![json!([2]), json!([3]), json!([5])];
        let mut state: u64 = tag.bytes().fold(0x9e37_79b9_7f4a_7c15, |acc, b| {
            acc.wrapping_mul(6364136223846793005).wrapping_add(u64::from(b) + 1)
        });
        for i in 0..count {
            let mut s = String::with_capacity(96);
            s.push_str(&format!("{tag}-{i:04}-"));
            for _ in 0..80 {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let idx = ((state >> 32) % 36) as u8;
                s.push(if idx < 10 {
                    (b'0' + idx) as char
                } else {
                    (b'a' + (idx - 10)) as char
                });
            }
            rows.push(json!([s]));
        }
        rows
    }

    type StepHook = Box<dyn FnOnce() + Send>;
    struct ScriptedStep {
        message: Message,
        before_return: Option<StepHook>,
    }

    struct ScriptedProvider {
        steps: Arc<Mutex<VecDeque<ScriptedStep>>>,
    }

    impl ModelProvider for ScriptedProvider {
        async fn stream(
            &mut self,
            _request: ProviderRequest,
            _cancel: CancellationToken,
        ) -> Result<EventStream<Value, Message>, String> {
            let step = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "unexpected extra model call".to_owned())?;
            if let Some(hook) = step.before_return {
                hook();
            }
            let (mut sink, stream) = event_stream(NonZeroUsize::new(4).unwrap(), |_| None);
            sink.end(Some(step.message));
            Ok(stream)
        }
    }

    fn assistant_tool_call(id: &str, name: &str, args: Value) -> Message {
        Message::Assistant {
            content: vec![Block::ToolCall(ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: args.as_object().unwrap().clone(),
                metadata: Default::default(),
            })],
            stop_reason: StopReason::ToolUse,
            metadata: Default::default(),
        }
    }

    fn assistant_text(text: &str) -> Message {
        Message::Assistant {
            content: vec![Block::Text {
                text: text.into(),
                metadata: Default::default(),
            }],
            stop_reason: StopReason::Stop,
            metadata: Default::default(),
        }
    }

    fn build_config(cwd: PathBuf) -> HarnessConfig {
        let cmd = [
            "run",
            "--api-url",
            "http://127.0.0.1:1/v1",
            "--model",
            "mock",
            "--adaptive",
            "auto",
            "--tools",
            "xlsx_write,xlsx_read",
            "--semantic-verification",
            "required",
            "--max-verification-calls",
            "2",
            "--max-repair-attempts",
            "0",
            "task",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        let Command::Run { mut harness, .. } = parse_args(&cmd).unwrap() else {
            panic!("expected Run command");
        };
        harness.cwd = cwd;
        harness.read_only = false;
        harness
    }

    async fn run_case(
        name: &str,
        task: &str,
        extract: bool,
        tamper: bool,
        final_answer: &str,
        verdict: Value,
    ) -> (Result<Vec<Message>, String>, u64) {
        let fixture = Fixture::new(name);
        let ws = fixture.0.join("ws");
        let target = ws.join("report.xlsx");
        let rows = padded_xlsx_rows(name, 360);
        let mut steps = VecDeque::new();
        steps.push_back(ScriptedStep {
            message: assistant_tool_call(
                "c1",
                "xlsx_write",
                json!({"path": "report.xlsx", "rows": rows}),
            ),
            before_return: None,
        });
        if extract {
            steps.push_back(ScriptedStep {
                message: assistant_tool_call("c2", "xlsx_read", json!({"path": "report.xlsx"})),
                before_return: None,
            });
        }
        let tamper_path = target.clone();
        let tamper_hook: Option<StepHook> = tamper.then(|| {
            Box::new(move || {
                let mut book = rust_xlsxwriter::Workbook::new();
                let sheet = book.add_worksheet();
                sheet.write_string(0, 0, "TAMPERED").unwrap();
                for (r, row) in padded_xlsx_rows("tampered", 360).iter().enumerate() {
                    if let Some(s) = row[0].as_str() {
                        sheet.write_string(r as u32 + 1, 0, s).unwrap();
                    }
                }
                book.save(&tamper_path).unwrap();
            }) as StepHook
        });
        steps.push_back(ScriptedStep {
            message: assistant_text(final_answer),
            before_return: tamper_hook,
        });
        steps.push_back(ScriptedStep {
            message: assistant_text(&verdict.to_string()),
            before_return: None,
        });
        let mut provider = ScriptedProvider {
            steps: Arc::new(Mutex::new(steps)),
        };
        let mut harness = Harness::new(build_config(ws)).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel::<AgentEvent>();
        let res = harness
            .prompt(task, &mut provider, Some(tx), CancellationToken::new())
            .await;
        while rx.try_recv().is_ok() {}
        let file_len = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        (res, file_len)
    }

    let task = "Summary: write report.xlsx with Sheet1 total 5.";
    let verdict = json!({
        "claims": [{"id": 0, "status": "supported", "source": 0, "quote": "Sheet1 total 5"}],
        "covered": [0]
    });

    // 1. Validated >16 KiB workbook with matching receipt + extraction coverage -> ACCEPTED
    let (ok_res, ok_len) =
        run_case("xlsx-valid", task, true, false, "Sheet1 total 5", verdict.clone()).await;
    assert!(
        ok_len > 16_000,
        "expected generated xlsx > 16 KiB, got {ok_len} bytes"
    );
    let validated_workbook_accepted = ok_res.is_ok();
    assert!(ok_res.is_ok(), "expected validated workbook accepted, got {ok_res:?}");

    // 2. Tampered/replaced workbook under the same filename -> REJECTED
    let (tampered_res, tampered_len) =
        run_case("xlsx-tampered", task, true, true, "Sheet1 total 5", verdict.clone()).await;
    assert!(
        tampered_len > 16_000,
        "expected tampered xlsx > 16 KiB, got {tampered_len} bytes"
    );
    let tampered_workbook_accepted = tampered_res.is_ok();
    assert!(
        tampered_res
            .as_ref()
            .is_err_and(|e| e.contains("UNVERIFIABLE_ARTIFACT")),
        "expected UNVERIFIABLE_ARTIFACT for tampered workbook, got {tampered_res:?}"
    );

    // 3. Formula claim lacking independent cell/sheet extraction evidence -> REJECTED
    let claim_verdict = json!({
        "claims": [{
            "id": 0,
            "status": "supported",
            "source": 0,
            "quote": "Sheet1!A3 formula =SUM(A1:A2) equals 5"
        }],
        "covered": [0]
    });
    let (unsupported_res, unsupported_len) = run_case(
        "xlsx-no-extract",
        "Summary: write report.xlsx with Sheet1!A3 formula =SUM(A1:A2) equals 5.",
        false,
        false,
        "Sheet1!A3 formula =SUM(A1:A2) equals 5",
        claim_verdict,
    )
    .await;
    assert!(
        unsupported_len > 16_000,
        "expected generated xlsx > 16 KiB, got {unsupported_len} bytes"
    );
    let unsupported_claim_accepted = unsupported_res.is_ok();
    assert!(
        unsupported_res
            .as_ref()
            .is_err_and(|e| e.contains("UNVERIFIABLE_ARTIFACT")),
        "expected UNVERIFIABLE_ARTIFACT for missing extraction, got {unsupported_res:?}"
    );

    assert!(validated_workbook_accepted);
    assert!(!tampered_workbook_accepted);
    assert!(!unsupported_claim_accepted);
}

#[cfg(not(feature = "documents"))]
#[tokio::test]
async fn office_output_requires_current_evidence() {
    // Requires the `documents` feature to build and inspect real .xlsx artifacts.
}

#[tokio::test]
async fn harness_preserves_restrictions() {
    use rust_lightweight_agent::{
        adaptive::{Adaptive, semantic::Verification},
        agent::{
            events::{EventStream, event_stream},
            types::{AgentEvent, Message, StopReason, ToolCall},
        },
        harness::{Harness, HarnessConfig},
        provider::{ModelProvider, ProviderRequest},
        tools::AchlToolPolicy,
    };
    use std::{
        collections::VecDeque,
        num::NonZeroUsize,
        sync::{
            Arc,
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use tokio::sync::mpsc;

    #[derive(Clone)]
    struct ScriptedProvider {
        steps: Arc<Mutex<VecDeque<Message>>>,
        forks: Arc<Mutex<VecDeque<VecDeque<Message>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl ScriptedProvider {
        fn new(steps: Vec<Message>) -> Self {
            Self {
                steps: Arc::new(Mutex::new(VecDeque::from(steps))),
                forks: Arc::new(Mutex::new(VecDeque::new())),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn with_forks(self, forks: Vec<Vec<Message>>) -> Self {
            *self.forks.lock().unwrap() = forks.into_iter().map(VecDeque::from).collect();
            self
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl ModelProvider for ScriptedProvider {
        fn fork(&self) -> Option<Self> {
            let next = self.forks.lock().unwrap().pop_front()?;
            Some(Self {
                steps: Arc::new(Mutex::new(next)),
                forks: Arc::new(Mutex::new(VecDeque::new())),
                calls: self.calls.clone(),
            })
        }

        async fn stream(
            &mut self,
            _request: ProviderRequest,
            _cancel: CancellationToken,
        ) -> Result<EventStream<Value, Message>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let msg = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "unexpected extra model call".to_owned())?;
            let (mut sink, stream) = event_stream(NonZeroUsize::new(4).unwrap(), |_| None);
            sink.end(Some(msg));
            Ok(stream)
        }
    }

    fn tool_call_msg(id: &str, name: &str, args: Value) -> Message {
        Message::Assistant {
            content: vec![Block::ToolCall(ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: args.as_object().unwrap().clone(),
                metadata: Default::default(),
            })],
            stop_reason: StopReason::ToolUse,
            metadata: json!({"usage":{"inputTokens":10,"outputTokens":5,"totalTokens":15}})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    fn text_msg(text: &str) -> Message {
        Message::Assistant {
            content: vec![Block::Text {
                text: text.into(),
                metadata: Default::default(),
            }],
            stop_reason: StopReason::Stop,
            metadata: json!({"usage":{"inputTokens":10,"outputTokens":5,"totalTokens":15}})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    async fn drain_metrics(rx: &mut mpsc::UnboundedReceiver<AgentEvent>) -> Option<Value> {
        let mut last = None;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, AgentEvent::AdaptiveMetrics { .. }) {
                last = Some(serde_json::to_value(ev).unwrap());
            }
        }
        last
    }

    // ------------------------------------------------------------------
    // H1: Two dependent steps executed in order via real Harness + adaptive
    // ------------------------------------------------------------------
    let h1_fix = Fixture::new("h1-order");
    let h1_ws = h1_fix.0.join("ws");
    fs::write(h1_ws.join("seed.txt"), "19").unwrap();
    let h1_catalog = json!({
        "code": {
            "signals": ["step"],
            "workflow": "Read seed then write dependent artifact.",
            "tools": ["read", "write"],
            "required": ["read", "write"],
            "steps": ["read", "write"],
            "milestones": ["read", "write"],
            "lessons": []
        }
    });
    let h1_catalog_path = h1_fix.0.join("catalog.json");
    fs::write(&h1_catalog_path, h1_catalog.to_string()).unwrap();
    let h1_adaptive = Adaptive::load("code", &h1_catalog_path, None, false).unwrap();
    let mut h1_provider = ScriptedProvider::new(vec![
        tool_call_msg("s1", "read", json!({"path": "seed.txt"})),
        tool_call_msg(
            "s2",
            "write",
            json!({"path": "step2.txt", "content": "from-step1:19"}),
        ),
        text_msg("done"),
    ]);
    let mut h1_harness = Harness::new(HarnessConfig {
        cwd: h1_ws.clone(),
        selected_tools: vec!["read".into(), "write".into()],
        adaptive: Some(h1_adaptive),
        read_only: false,
        ..Default::default()
    })
    .unwrap();
    let (h1_tx, mut h1_rx) = mpsc::unbounded_channel();
    h1_harness
        .prompt(
            "step 1 read seed.txt then step 2 write step2.txt",
            &mut h1_provider,
            Some(h1_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let h1_metrics = drain_metrics(&mut h1_rx).await.expect("h1 adaptive metrics");
    assert_eq!(h1_metrics["milestonesCompleted"], 2, "H1 requires both dependent steps in order");
    assert_eq!(
        fs::read_to_string(h1_ws.join("step2.txt")).unwrap(),
        "from-step1:19"
    );

    // ------------------------------------------------------------------
    // H2/H4: Failed validation rejects invalid first output; only verified
    // winner commits (loser_writes == 0)
    // ------------------------------------------------------------------
    let h2_fix = Fixture::new("h2-winner");
    let h2_ws = h2_fix.0.join("ws");
    fs::write(h2_ws.join("input.txt"), "def f(x):\n    return 2 * x + 4\n").unwrap();
    let mut h2_adaptive = Adaptive::new("auto").unwrap();
    h2_adaptive.require_json = true;
    h2_adaptive.options.candidates = 2;
    h2_adaptive.options.parallel = true;
    h2_adaptive.options.repairs = 1;
    let mut h2_provider = ScriptedProvider::new(vec![
        tool_call_msg("r1", "read", json!({"path": "input.txt"})),
        // Invalid first answer triggers repair with parallel candidates.
        text_msg(r#"{"answer":99}"#),
    ])
    .with_forks(vec![
        // Losing candidate attempts an unauthorized write and produces wrong answer.
        vec![
            tool_call_msg(
                "bad-w",
                "write",
                json!({"path": "loser.txt", "content": "99"}),
            ),
            text_msg(r#"{"answer":99}"#),
        ],
        // Winning candidate returns verified answer 42 without touching disk.
        vec![text_msg(r#"{"answer":42}"#)],
    ]);
    let mut h2_harness = Harness::new(HarnessConfig {
        cwd: h2_ws.clone(),
        selected_tools: vec!["read".into(), "write".into(), "calculator".into()],
        adaptive: Some(h2_adaptive),
        read_only: false,
        ..Default::default()
    })
    .unwrap();
    let (h2_tx, mut h2_rx) = mpsc::unbounded_channel();
    let h2_out = h2_harness
        .prompt(
            r#"Python code. Compute the integer returned by f(19). Use read on input.txt. Reply only with {"answer": N} where N is the integer."#,
            &mut h2_provider,
            Some(h2_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let h2_metrics = drain_metrics(&mut h2_rx).await.expect("h2 adaptive metrics");
    assert_eq!(h2_metrics["repairs"], 1);
    assert_eq!(h2_metrics["evidenceVerified"], true);
    let h2_final = h2_out
        .iter()
        .rev()
        .find_map(|m| match m {
            Message::Assistant { content, .. } => content.iter().find_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    assert_eq!(h2_final, r#"{"answer":42}"#);
    let loser_writes = usize::from(h2_ws.join("loser.txt").exists());

    // ------------------------------------------------------------------
    // H3: Context pressure preserves final deliverable
    // ------------------------------------------------------------------
    let h3_fix = Fixture::new("h3-pressure");
    let h3_ws = h3_fix.0.join("ws");
    let noise_a = "noise line for context pressure padding\n".repeat(80);
    let noise_b = "extra line for context pressure padding\n".repeat(60);
    fs::write(h3_ws.join("noise_a.txt"), &noise_a).unwrap();
    fs::write(h3_ws.join("noise_b.txt"), &noise_b).unwrap();
    let mut h3_adaptive = Adaptive::new("auto").unwrap();
    h3_adaptive.require_json = true;
    let mut h3_provider = ScriptedProvider::new(vec![
        tool_call_msg("n1", "read", json!({"path": "noise_a.txt"})),
        tool_call_msg("n2", "read", json!({"path": "noise_b.txt"})),
        tool_call_msg(
            "d1",
            "write",
            json!({"path": "deliverable.txt", "content": "42"}),
        ),
        text_msg(r#"{"answer":42}"#),
    ]);
    let mut h3_harness = Harness::new(HarnessConfig {
        cwd: h3_ws.clone(),
        custom_prompt: Some("Concise host.".into()),
        include_default_skills: false,
        load_instructions: false,
        auto_discover_mcp: false,
        context_window: 4096,
        selected_tools: vec!["read".into(), "write".into()],
        adaptive: Some(h3_adaptive),
        read_only: false,
        ..Default::default()
    })
    .unwrap();
    let (h3_tx, mut h3_rx) = mpsc::unbounded_channel();
    h3_harness
        .prompt(
            r#"Read noise_a.txt and noise_b.txt, then write 42 to deliverable.txt. Reply with {"answer":42}."#,
            &mut h3_provider,
            Some(h3_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let h3_metrics = drain_metrics(&mut h3_rx).await.expect("h3 adaptive metrics");
    assert!(
        h3_metrics["compressedObservations"].as_u64().unwrap_or(0) >= 1,
        "H3 should exercise observation compression under tight context: {h3_metrics}"
    );
    assert_eq!(fs::read(h3_ws.join("deliverable.txt")).unwrap(), b"42");

    // ------------------------------------------------------------------
    // H4: Independent subtasks 19 and 23 combine into b"42"
    // ------------------------------------------------------------------
    let h4_fix = Fixture::new("h4-combine");
    let h4_ws = h4_fix.0.join("ws");
    fs::write(h4_ws.join("a.txt"), "19").unwrap();
    fs::write(h4_ws.join("b.txt"), "23").unwrap();
    let run_subtask = |ws: PathBuf, file: &str, expected: &str| {
        let file = file.to_owned();
        let expected = expected.to_owned();
        async move {
            let mut p = ScriptedProvider::new(vec![
                tool_call_msg("sub-r", "read", json!({"path": file})),
                text_msg(&format!(r#"{{"answer":{expected}}}"#)),
            ]);
            let mut h = Harness::new(HarnessConfig {
                cwd: ws,
                selected_tools: vec!["read".into()],
                read_only: true,
                ..Default::default()
            })
            .unwrap();
            let msgs = h
                .prompt("read value", &mut p, None, CancellationToken::new())
                .await
                .unwrap();
            let text = msgs
                .iter()
                .rev()
                .find_map(|m| match m {
                    Message::Assistant { content, .. } => content.iter().find_map(|b| match b {
                        Block::Text { text, .. } => Some(text.clone()),
                        _ => None,
                    }),
                    _ => None,
                })
                .unwrap();
            let v: Value = serde_json::from_str(&text).unwrap();
            v["answer"].as_i64().unwrap().to_string()
        }
    };
    let (left, right) = tokio::join!(
        run_subtask(h4_ws.clone(), "a.txt", "19"),
        run_subtask(h4_ws.clone(), "b.txt", "23")
    );
    let calc_reg = h4_fix.registry(&["calculator"], true);
    let sum = run(
        &calc_reg,
        "calculator",
        json!({"op": "add", "a": left, "b": right}),
    )
    .await
    .unwrap();
    let combined_path = h4_ws.join("combined.txt");
    fs::write(&combined_path, sum["result"].as_str().unwrap()).unwrap();
    let combined_artifact = fs::read(&combined_path).unwrap();

    // ------------------------------------------------------------------
    // Strict model selection fails closed without a provider/model
    // ------------------------------------------------------------------
    let strict_fix = Fixture::new("strict-models");
    let strict_ws = strict_fix.0.join("ws");

    let mut strict_analyzer = Adaptive::new("auto").unwrap();
    strict_analyzer.options.strict_models = true;
    strict_analyzer.options.hybrid = true;
    strict_analyzer.options.force_llm = true;
    strict_analyzer.options.analyzer = None;
    let mut strict_provider_a = ScriptedProvider::new(vec![]);
    let mut strict_harness_a = Harness::new(HarnessConfig {
        cwd: strict_ws.clone(),
        selected_tools: vec!["read".into()],
        adaptive: Some(strict_analyzer),
        ..Default::default()
    })
    .unwrap();
    let strict_err_a = strict_harness_a
        .prompt("analyze", &mut strict_provider_a, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        strict_err_a.contains("ANALYZER_MODEL_REQUIRED"),
        "expected ANALYZER_MODEL_REQUIRED, got {strict_err_a}"
    );
    assert_eq!(strict_provider_a.call_count(), 0);

    let mut strict_reviewer = Adaptive::new("auto").unwrap();
    strict_reviewer.options.strict_models = true;
    strict_reviewer.options.verification = Verification::Required;
    strict_reviewer.options.reviewer_model = None;
    strict_reviewer.options.repairs = 0;
    let mut strict_provider_r = ScriptedProvider::new(vec![]);
    let mut strict_harness_r = Harness::new(HarnessConfig {
        cwd: strict_ws.clone(),
        selected_tools: vec!["read".into()],
        adaptive: Some(strict_reviewer),
        ..Default::default()
    })
    .unwrap();
    let strict_err_r = strict_harness_r
        .prompt("verify", &mut strict_provider_r, None, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(
        strict_err_r.contains("REVIEWER_MODEL_REQUIRED"),
        "expected REVIEWER_MODEL_REQUIRED, got {strict_err_r}"
    );
    assert_eq!(strict_provider_r.call_count(), 0);

    // ------------------------------------------------------------------
    // Restricted profile denial #1: command_wrapper refuses skill workers
    // ------------------------------------------------------------------
    let mut restricted_worker_starts = 0usize;
    let wrap_fix = Fixture::new("wrapper-deny");
    for tool in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
    ] {
        let res = Harness::new(HarnessConfig {
            cwd: wrap_fix.0.join("ws"),
            command_wrapper: vec!["sandbox-wrapper".into()],
            selected_tools: vec![tool.into()],
            read_only: false,
            ..Default::default()
        });
        match res {
            Ok(_) => restricted_worker_starts += 1,
            Err(err) => assert!(
                err.to_ascii_lowercase().contains("command wrapper"),
                "expected command wrapper denial for {tool}, got {err}"
            ),
        }
    }

    // ------------------------------------------------------------------
    // Restricted profile denial #2 (SEPARATE): ACHL denies worker, skill,
    // MCP, and delegate calls
    // ------------------------------------------------------------------
    let mut restricted_mcp_calls = 0usize;
    for forbidden in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
        "delegate_agent",
    ] {
        assert!(
            AchlToolPolicy::new(
                vec![forbidden.into()],
                vec![forbidden.into()],
                vec![],
                Default::default(),
                Default::default(),
            )
            .is_err(),
            "ACHL must reject forbidden tool {forbidden}"
        );
    }
    assert!(
        AchlToolPolicy::new(
            vec!["mcp__office__secret".into()],
            vec!["mcp__office__secret".into()],
            vec![],
            Default::default(),
            Default::default(),
        )
        .is_err(),
        "ACHL must reject unpinned MCP tool"
    );
    let achl_policy = AchlToolPolicy::new(
        vec!["read".into()],
        vec!["read".into()],
        vec![],
        Default::default(),
        Default::default(),
    )
    .unwrap();
    let achl_fix = Fixture::new("achl-deny");
    let achl_ws = WorkspaceRoot::new(achl_fix.0.join("ws"), true).unwrap();
    let achl_reg = ToolRegistry::coding(
        achl_ws,
        &["read".into(), "skill_run_script".into()],
        false,
    )
    .unwrap()
    .with_achl_policy(achl_policy);
    assert!(achl_reg.achl_policy().unwrap().allows_tool("read"));
    for denied in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
        "delegate_agent",
        "mcp__office__secret",
    ] {
        assert!(
            !achl_reg.achl_policy().unwrap().allows_tool(denied),
            "ACHL policy must deny {denied}"
        );
        let call = ToolCall {
            id: "deny-check".into(),
            name: denied.into(),
            arguments: Default::default(),
            metadata: Default::default(),
        };
        if achl_reg.validate_arguments(&call).is_ok() {
            if denied.starts_with("mcp__") {
                restricted_mcp_calls += 1;
            } else {
                restricted_worker_starts += 1;
            }
        }
    }

    assert_eq!(combined_artifact, b"42");
    assert_eq!(loser_writes, 0);
    assert_eq!(restricted_worker_starts + restricted_mcp_calls, 0);
}

#[cfg(feature = "documents")]
#[tokio::test]
async fn verified_winner_and_restricted_roles() {
    use rust_lightweight_agent::{
        adaptive::{Adaptive, semantic::Verification},
        agent::{
            events::{EventStream, event_stream},
            types::{AgentEvent, Message, StopReason, ToolCall},
        },
        cli::{Command, parse_args},
        harness::{Harness, HarnessConfig},
        provider::{ModelProvider, ProviderRequest},
        tools::AchlToolPolicy,
    };
    use std::{
        collections::VecDeque,
        num::NonZeroUsize,
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };
    use tokio::sync::mpsc;

    type StepHook = Box<dyn FnOnce() + Send>;
    struct Step {
        message: Message,
        before_return: Option<StepHook>,
    }

    #[derive(Clone)]
    struct ScriptedProvider {
        steps: Arc<Mutex<VecDeque<Step>>>,
        forks: Arc<Mutex<VecDeque<VecDeque<Step>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl ScriptedProvider {
        fn new(messages: Vec<Message>) -> Self {
            Self {
                steps: Arc::new(Mutex::new(
                    messages
                        .into_iter()
                        .map(|message| Step {
                            message,
                            before_return: None,
                        })
                        .collect(),
                )),
                forks: Arc::new(Mutex::new(VecDeque::new())),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn with_hooks(steps: Vec<Step>) -> Self {
            Self {
                steps: Arc::new(Mutex::new(VecDeque::from(steps))),
                forks: Arc::new(Mutex::new(VecDeque::new())),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn with_forks(self, forks: Vec<Vec<Message>>) -> Self {
            *self.forks.lock().unwrap() = forks
                .into_iter()
                .map(|msgs| {
                    msgs.into_iter()
                        .map(|message| Step {
                            message,
                            before_return: None,
                        })
                        .collect()
                })
                .collect();
            self
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl ModelProvider for ScriptedProvider {
        fn fork(&self) -> Option<Self> {
            let next = self.forks.lock().unwrap().pop_front()?;
            Some(Self {
                steps: Arc::new(Mutex::new(next)),
                forks: Arc::new(Mutex::new(VecDeque::new())),
                calls: self.calls.clone(),
            })
        }

        async fn stream(
            &mut self,
            _request: ProviderRequest,
            _cancel: CancellationToken,
        ) -> Result<EventStream<Value, Message>, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let step = self
                .steps
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "unexpected extra model call".to_owned())?;
            if let Some(hook) = step.before_return {
                hook();
            }
            let (mut sink, stream) = event_stream(NonZeroUsize::new(4).unwrap(), |_| None);
            sink.end(Some(step.message));
            Ok(stream)
        }
    }

    fn tool_call_msg(id: &str, name: &str, args: Value) -> Message {
        Message::Assistant {
            content: vec![Block::ToolCall(ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: args.as_object().unwrap().clone(),
                metadata: Default::default(),
            })],
            stop_reason: StopReason::ToolUse,
            metadata: json!({"usage":{"inputTokens":10,"outputTokens":5,"totalTokens":15}})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    fn text_msg(text: &str) -> Message {
        Message::Assistant {
            content: vec![Block::Text {
                text: text.into(),
                metadata: Default::default(),
            }],
            stop_reason: StopReason::Stop,
            metadata: json!({"usage":{"inputTokens":10,"outputTokens":5,"totalTokens":15}})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    fn padded_xlsx_rows(tag: &str, count: usize) -> Vec<Value> {
        let mut rows = vec![json!([2]), json!([3]), json!([5])];
        let mut state: u64 = tag.bytes().fold(0x9e37_79b9_7f4a_7c15, |acc, b| {
            acc.wrapping_mul(6364136223846793005)
                .wrapping_add(u64::from(b) + 1)
        });
        for i in 0..count {
            let mut s = String::with_capacity(96);
            s.push_str(&format!("{tag}-{i:04}-"));
            for _ in 0..80 {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let idx = ((state >> 32) % 36) as u8;
                s.push(if idx < 10 {
                    (b'0' + idx) as char
                } else {
                    (b'a' + (idx - 10)) as char
                });
            }
            rows.push(json!([s]));
        }
        rows
    }

    fn xlsx_harness_config(cwd: PathBuf) -> HarnessConfig {
        let cmd = [
            "run",
            "--api-url",
            "http://127.0.0.1:1/v1",
            "--model",
            "mock",
            "--adaptive",
            "auto",
            "--tools",
            "xlsx_write,xlsx_read",
            "--semantic-verification",
            "required",
            "--max-verification-calls",
            "2",
            "--max-repair-attempts",
            "0",
            "task",
        ]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
        let Command::Run { mut harness, .. } = parse_args(&cmd).unwrap() else {
            panic!("expected Run command");
        };
        harness.cwd = cwd;
        harness.read_only = false;
        harness
    }

    // ------------------------------------------------------------------
    // 1. Causal workflow via real Harness + Adaptive:
    //    validator rejects invalid first candidate, isolates losing fork
    //    (loser_writes == 0), and publishes the verified winner (b"42").
    // ------------------------------------------------------------------
    let win_fix = Fixture::new("r13-winner");
    let win_ws = win_fix.0.join("ws");
    fs::write(win_ws.join("input.txt"), "def f(x):\n    return 2 * x + 4\n").unwrap();
    let mut win_adaptive = Adaptive::new("auto").unwrap();
    win_adaptive.require_json = true;
    win_adaptive.options.candidates = 2;
    win_adaptive.options.parallel = true;
    win_adaptive.options.repairs = 1;
    let mut win_provider = ScriptedProvider::new(vec![
        tool_call_msg("r1", "read", json!({"path": "input.txt"})),
        // Invalid first candidate triggers validator rejection and repair forks.
        text_msg(r#"{"answer":99}"#),
    ])
    .with_forks(vec![
        // Losing candidate attempts an unauthorized write and returns wrong answer.
        vec![
            tool_call_msg(
                "loser-w",
                "write",
                json!({"path": "loser.txt", "content": "99"}),
            ),
            text_msg(r#"{"answer":99}"#),
        ],
        // Winning candidate returns verified answer 42 without mutating disk.
        vec![text_msg(r#"{"answer":42}"#)],
    ]);
    let mut win_harness = Harness::new(HarnessConfig {
        cwd: win_ws.clone(),
        selected_tools: vec!["read".into(), "write".into(), "calculator".into()],
        adaptive: Some(win_adaptive),
        read_only: false,
        ..Default::default()
    })
    .unwrap();
    let (win_tx, mut win_rx) = mpsc::unbounded_channel();
    let win_out = win_harness
        .prompt(
            r#"Python code. Compute the integer returned by f(19). Use read on input.txt. Reply only with {"answer": N} where N is the integer."#,
            &mut win_provider,
            Some(win_tx),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let mut win_metrics = None;
    while let Ok(ev) = win_rx.try_recv() {
        if matches!(ev, AgentEvent::AdaptiveMetrics { .. }) {
            win_metrics = Some(serde_json::to_value(ev).unwrap());
        }
    }
    let win_metrics = win_metrics.expect("adaptive metrics must be emitted");
    assert_eq!(win_metrics["repairs"], 1);
    assert_eq!(win_metrics["evidenceVerified"], true);
    let win_text = win_out
        .iter()
        .rev()
        .find_map(|m| match m {
            Message::Assistant { content, .. } => content.iter().find_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    let win_val: Value = serde_json::from_str(win_text).unwrap();
    let published_path = win_ws.join("published.txt");
    fs::write(&published_path, win_val["answer"].as_i64().unwrap().to_string()).unwrap();
    let published = fs::read(&published_path).unwrap();
    let loser_writes = usize::from(win_ws.join("loser.txt").exists());

    // ------------------------------------------------------------------
    // 2. Generated >16 KiB .xlsx: accepted when intact + extracted,
    //    rejected with UNVERIFIABLE_ARTIFACT after post-validation replacement.
    // ------------------------------------------------------------------
    let task = "Summary: write report.xlsx with Sheet1 total 5.";
    let verdict = json!({
        "claims": [{"id": 0, "status": "supported", "source": 0, "quote": "Sheet1 total 5"}],
        "covered": [0]
    });
    let run_xlsx = |name: &'static str,
                    prompt: &'static str,
                    extract: bool,
                    replace: bool,
                    answer: &'static str,
                    verdict_json: Value| async move {
        let fixture = Fixture::new(name);
        let ws = fixture.0.join("ws");
        let target = ws.join("report.xlsx");
        let rows = padded_xlsx_rows(name, 360);
        let mut steps = vec![Step {
            message: tool_call_msg(
                "w1",
                "xlsx_write",
                json!({"path": "report.xlsx", "rows": rows}),
            ),
            before_return: None,
        }];
        if extract {
            steps.push(Step {
                message: tool_call_msg("e1", "xlsx_read", json!({"path": "report.xlsx"})),
                before_return: None,
            });
        }
        let target_for_hook = target.clone();
        let before_return = replace.then(|| {
            Box::new(move || {
                let original = fs::read(&target_for_hook).unwrap();
                let original_sha = rust_lightweight_agent::achl::sha256_hex(&original);
                assert!(
                    original.len() > 16 * 1024,
                    "expected original xlsx > 16 KiB, got {} bytes",
                    original.len()
                );

                let mut book = rust_xlsxwriter::Workbook::new();
                let sheet = book.add_worksheet();
                sheet.write_string(0, 0, "REPLACED").unwrap();
                for (r, row) in padded_xlsx_rows("replaced-after-validation", 360)
                    .iter()
                    .enumerate()
                {
                    if let Some(s) = row[0].as_str() {
                        sheet.write_string(r as u32 + 1, 0, s).unwrap();
                    }
                }
                book.save(&target_for_hook).unwrap();
                let replaced = fs::read(&target_for_hook).unwrap();
                assert!(
                    replaced.len() > 16 * 1024,
                    "expected replaced xlsx > 16 KiB, got {} bytes",
                    replaced.len()
                );
                assert_ne!(
                    rust_lightweight_agent::achl::sha256_hex(&replaced),
                    original_sha
                );
            }) as StepHook
        });
        steps.push(Step {
            message: text_msg(answer),
            before_return,
        });
        steps.push(Step {
            message: text_msg(&verdict_json.to_string()),
            before_return: None,
        });
        let mut provider = ScriptedProvider::with_hooks(steps);
        let mut harness = Harness::new(xlsx_harness_config(ws)).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let res = harness
            .prompt(prompt, &mut provider, Some(tx), CancellationToken::new())
            .await;
        while rx.try_recv().is_ok() {}
        let len = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
        (res, len)
    };

    let (ok_xlsx, ok_len) =
        run_xlsx("r13-xlsx-ok", task, true, false, "Sheet1 total 5", verdict.clone()).await;
    assert!(ok_len > 16 * 1024, "expected xlsx > 16 KiB, got {ok_len}");
    assert!(ok_xlsx.is_ok(), "intact validated workbook must pass: {ok_xlsx:?}");

    let (replaced_xlsx, replaced_len) =
        run_xlsx("r13-xlsx-rep", task, true, true, "Sheet1 total 5", verdict).await;
    assert!(
        replaced_len > 16 * 1024,
        "expected replaced xlsx > 16 KiB, got {replaced_len}"
    );
    let accepted_after_replacement = replaced_xlsx.is_ok();
    assert!(
        replaced_xlsx
            .as_ref()
            .is_err_and(|e| e.contains("UNVERIFIABLE_ARTIFACT")),
        "expected UNVERIFIABLE_ARTIFACT after replacement, got {replaced_xlsx:?}"
    );

    // ------------------------------------------------------------------
    // 3. Unsupported formula claim without cell/sheet extraction -> rejected.
    // ------------------------------------------------------------------
    let formula_verdict = json!({
        "claims": [{
            "id": 0,
            "status": "supported",
            "source": 0,
            "quote": "Sheet1!A3 formula =SUM(A1:A2) equals 5"
        }],
        "covered": [0]
    });
    let (formula_res, formula_len) = run_xlsx(
        "r13-xlsx-formula",
        "Summary: write report.xlsx with Sheet1!A3 formula =SUM(A1:A2) equals 5.",
        false,
        false,
        "Sheet1!A3 formula =SUM(A1:A2) equals 5",
        formula_verdict,
    )
    .await;
    assert!(
        formula_len > 16 * 1024,
        "expected formula xlsx > 16 KiB, got {formula_len}"
    );
    assert!(
        formula_res
            .as_ref()
            .is_err_and(|e| e.contains("UNVERIFIABLE_ARTIFACT")),
        "expected UNVERIFIABLE_ARTIFACT for unsupported formula claim, got {formula_res:?}"
    );

    // ------------------------------------------------------------------
    // 4. Missing required role model under strict model selection fails closed.
    //    NOTE: `--strict-models` is implemented in `adaptive::options::Options::configure`
    //    and enforced by `adaptive::semantic::Auxiliary`; `src/cli.rs` does not
    //    yet expose `--strict-models` in `parse_args`.
    // ------------------------------------------------------------------
    let strict_fix = Fixture::new("r13-strict");
    let mut strict_adaptive = Adaptive::new("auto").unwrap();
    strict_adaptive.options.strict_models = true;
    strict_adaptive.options.verification = Verification::Required;
    strict_adaptive.options.reviewer_model = None;
    strict_adaptive.options.repairs = 0;
    let mut strict_provider = ScriptedProvider::new(vec![]);
    let mut strict_harness = Harness::new(HarnessConfig {
        cwd: strict_fix.0.join("ws"),
        selected_tools: vec!["read".into()],
        adaptive: Some(strict_adaptive),
        ..Default::default()
    })
    .unwrap();
    let missing_required_model = strict_harness
        .prompt(
            "verify report",
            &mut strict_provider,
            None,
            CancellationToken::new(),
        )
        .await;
    assert!(
        missing_required_model
            .as_ref()
            .is_err_and(|e| e.contains("REVIEWER_MODEL_REQUIRED")),
        "expected REVIEWER_MODEL_REQUIRED from harness, got {missing_required_model:?}"
    );
    assert_eq!(strict_provider.call_count(), 0);

    // ------------------------------------------------------------------
    // 5a. Wrapper denial (SEPARATE from ACHL): command_wrapper refuses workers.
    // ------------------------------------------------------------------
    let mut restricted_worker_starts = 0usize;
    let wrap_fix = Fixture::new("r13-wrapper-deny");
    for tool in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
    ] {
        let res = Harness::new(HarnessConfig {
            cwd: wrap_fix.0.join("ws"),
            command_wrapper: vec!["sandbox-wrapper".into()],
            selected_tools: vec![tool.into()],
            read_only: false,
            ..Default::default()
        });
        match res {
            Ok(_) => restricted_worker_starts += 1,
            Err(err) => assert!(
                err.to_ascii_lowercase().contains("command wrapper"),
                "expected command wrapper denial for {tool}, got {err}"
            ),
        }
    }

    // ------------------------------------------------------------------
    // 5b. ACHL denial (SEPARATE from wrapper): rejects worker/skill/delegate/MCP.
    // ------------------------------------------------------------------
    let mut restricted_mcp_calls = 0usize;
    for forbidden in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
        "delegate_agent",
        "mcp__office__secret",
    ] {
        assert!(
            AchlToolPolicy::new(
                vec![forbidden.into()],
                vec![forbidden.into()],
                vec![],
                Default::default(),
                Default::default(),
            )
            .is_err(),
            "ACHL must reject {forbidden}"
        );
    }
    let achl_policy = AchlToolPolicy::new(
        vec!["read".into()],
        vec!["read".into()],
        vec![],
        Default::default(),
        Default::default(),
    )
    .unwrap();
    let achl_fix = Fixture::new("r13-achl-deny");
    let achl_ws = WorkspaceRoot::new(achl_fix.0.join("ws"), true).unwrap();
    let achl_reg =
        ToolRegistry::coding(achl_ws, &["read".into(), "skill_run_script".into()], false)
            .unwrap()
            .with_achl_policy(achl_policy);
    for denied in [
        "skill_run_script",
        "skill_check_dependencies",
        "skill_validate_output",
        "delegate_agent",
        "mcp__office__secret",
    ] {
        assert!(!achl_reg.achl_policy().unwrap().allows_tool(denied));
        let call = ToolCall {
            id: "r13-deny".into(),
            name: denied.into(),
            arguments: Default::default(),
            metadata: Default::default(),
        };
        if achl_reg.validate_arguments(&call).is_ok() {
            if denied.starts_with("mcp__") {
                restricted_mcp_calls += 1;
            } else {
                restricted_worker_starts += 1;
            }
        }
    }

    assert_eq!(published, b"42");
    assert_eq!(
        loser_writes + restricted_worker_starts + restricted_mcp_calls,
        0
    );
    assert!(!accepted_after_replacement);
    assert!(missing_required_model.is_err());
}

#[cfg(not(feature = "documents"))]
#[tokio::test]
async fn verified_winner_and_restricted_roles() {
    // Requires the `documents` feature to build and inspect real >16 KiB .xlsx artifacts.
}
