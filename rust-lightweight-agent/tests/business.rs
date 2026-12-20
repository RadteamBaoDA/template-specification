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
