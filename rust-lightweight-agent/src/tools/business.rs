//! Opt-in native tools. Inputs are local data only.
use super::{AgentToolResult, Block, Fields, ToolMetadata, ToolOrigin, WorkspaceRoot};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::{fs, io::Read};
use tokio_util::sync::CancellationToken;

const FILE_LIMIT: u64 = 8 * 1024 * 1024;
const OUTPUT_LIMIT: usize = 64 * 1024;

pub(super) fn supports(name: &str) -> bool {
    matches!(
        name,
        "calculator" | "csv_aggregate" | "json_schema" | "citation_check" | "html_extract"
    ) || (cfg!(feature = "documents")
        && matches!(
            name,
            "document_inspect"
                | "document_render"
                | "vision_extract"
                | "vision_analyze"
                | "chart_extract"
                | "spreadsheet_recalculate"
                | "spreadsheet_validate"
                | "docx_read"
                | "xlsx_read"
                | "xlsx_write"
                | "docx_write"
                | "pdf_extract"
        ))
}

pub(crate) fn metadata(name: &str) -> Option<ToolMetadata> {
    let string = json!({"type":"string","minLength":1});
    let (description, properties, required) = match name {
        "calculator" => (
            "Apply one checked decimal operation to two decimal strings.",
            json!({"op":{"type":"string","enum":["add","subtract","multiply","divide"]},"a":string,"b":string}),
            vec!["op", "a", "b"],
        ),
        "csv_aggregate" => (
            "Summarize a named decimal column of a local UTF-8 CSV with headers. Returns count, sum, min, max and mean.",
            json!({"path":string,"column":string}),
            vec!["path", "column"],
        ),
        "json_schema" => (
            "Validate a JSON value against an inline JSON Schema. No external references.",
            json!({"schema":{"type":["object","boolean"]},"instance":{}}),
            vec!["schema", "instance"],
        ),
        "citation_check" => (
            "Check an exact nonblank quote against a local UTF-8 source. Returns first byte offset and line, not semantic entailment.",
            json!({"path":string,"quote":string}),
            vec!["path", "quote"],
        ),
        "html_extract" => (
            "Extract text and href for a CSS selector in a local UTF-8 HTML file. No script execution or network.",
            json!({"path":string,"selector":{"type":"string","minLength":1,"maxLength":256}}),
            vec!["path", "selector"],
        ),
        #[cfg(feature = "documents")]
        "xlsx_read" => (
            "Read cached cells in a named worksheet or the first. Coordinates are one-based.",
            json!({"path":string,"sheet":string}),
            vec!["path"],
        ),
        #[cfg(feature = "documents")]
        "xlsx_write" => (
            "Create a new .xlsx workbook with one sheet. Strings are literal. Use numbers for numeric cells.",
            json!({"path":string,"rows":{"type":"array","minItems":1,"maxItems":10000,"items":{"type":"array","minItems":1,"maxItems":256,"items":{"type":["string","number","boolean","null"]}}}}),
            vec!["path", "rows"],
        ),
        #[cfg(feature = "documents")]
        "docx_read" => (
            "Read Word document body paragraphs with one-based paragraph and table coordinates. No external relationships.",
            json!({"path":string}),
            vec!["path"],
        ),
        #[cfg(feature = "documents")]
        "docx_write" => (
            "Create a new plain .docx with one paragraph per string.",
            json!({"path":string,"paragraphs":{"type":"array","items":{"type":"string"},"minItems":1,"maxItems":10000}}),
            vec!["path", "paragraphs"],
        ),
        #[cfg(feature = "documents")]
        "document_inspect" => (
            "Inspect local document signature and size. Does not establish evidence coverage.",
            json!({"path":string}),
            vec!["path"],
        ),
        #[cfg(feature = "documents")]
        "spreadsheet_recalculate" | "spreadsheet_validate" => (
            "Recalculate a private workbook copy. Compare computed and cached values by sheet and cell.",
            json!({"path":string,"sheet":string}),
            vec!["path"],
        ),
        #[cfg(feature = "documents")]
        "document_render" | "vision_extract" | "vision_analyze" | "chart_extract" => (
            "Render one page from PDF/Office or a PNG/JPEG. Use vision_extract for OCR, vision_analyze for layout and chart_extract for chart data. Start at page 1.",
            json!({"path":string,"page":{"type":"integer","minimum":1,"maximum":256}}),
            vec!["path"],
        ),
        #[cfg(feature = "documents")]
        "pdf_extract" => (
            "Extract embedded text from a local PDF without OCR.",
            json!({"path":string}),
            vec!["path"],
        ),
        _ => return None,
    };
    Some(ToolMetadata {
        name: name.into(),
        description: description.into(),
        parameters: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
        prompt_snippet: description.into(),
        prompt_guidelines: vec![],
        read_only: !matches!(name, "xlsx_write" | "docx_write"),
        origin: ToolOrigin::System,
    })
}

pub(crate) fn validate(meta: &ToolMetadata, args: &Value) -> Result<(), String> {
    if args.to_string().len() > 256 * 1024 {
        return Err("Business arguments exceed 256 KiB".into());
    }
    let validator = jsonschema::validator_for(&meta.parameters).map_err(err)?;
    validator
        .validate(args)
        .map_err(|e| format!("Invalid {} argument at {}", meta.name, e.instance_path()))
}

pub(super) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(super) fn load(ws: &WorkspaceRoot, path: &str) -> Result<Vec<u8>, String> {
    let target = ws.resolve_existing(path)?;
    let metadata = fs::metadata(&target).map_err(err)?;
    if !metadata.is_file() || metadata.len() > FILE_LIMIT {
        return Err("Expected regular file up to 8 MiB".into());
    }
    let mut data = Vec::new();
    fs::File::open(target)
        .map_err(err)?
        .take(FILE_LIMIT + 1)
        .read_to_end(&mut data)
        .map_err(err)?;
    if data.len() as u64 > FILE_LIMIT {
        return Err("File exceeds 8 MiB".into());
    }
    Ok(data)
}

fn parse_decimal(value: &str) -> Result<Decimal, String> {
    Decimal::from_str_exact(value.trim()).map_err(|_| "Invalid or unrepresentable decimal".into())
}

pub(crate) fn calculate(args: &Value) -> Result<Value, String> {
    let a = parse_decimal(args["a"].as_str().unwrap())?;
    let b = parse_decimal(args["b"].as_str().unwrap())?;
    let result = match args["op"].as_str().unwrap() {
        "add" => a.checked_add(b),
        "subtract" => a.checked_sub(b),
        "multiply" => a.checked_mul(b),
        "divide" => a.checked_div(b),
        _ => unreachable!(),
    }
    .ok_or("Decimal overflow or division by zero")?;
    Ok(json!({"result":result.normalize().to_string()}))
}

fn aggregate(data: &[u8], column: &str, cancel: &CancellationToken) -> Result<Value, String> {
    let mut reader = csv::Reader::from_reader(data);
    let headers = reader.headers().map_err(err)?;
    let mut matches = headers.iter().enumerate().filter(|(_, h)| *h == column);
    let (index, _) = matches.next().ok_or("Column not found")?;
    if matches.next().is_some() {
        return Err("Ambiguous column".into());
    }
    let (mut sum, mut min, mut max, mut count) = (Decimal::ZERO, Decimal::MAX, Decimal::MIN, 0u32);
    for row in reader.records() {
        if cancel.is_cancelled() {
            return Err("Operation aborted".into());
        }
        let row = row.map_err(err)?;
        let value =
            parse_decimal(&row[index]).map_err(|e| format!("{e} at record {}", count + 1))?;
        sum = sum.checked_add(value).ok_or("Decimal overflow")?;
        min = min.min(value);
        max = max.max(value);
        count += 1;
    }
    let mean = sum
        .checked_div(Decimal::from(count))
        .ok_or("CSV has no data")?;
    Ok(
        json!({"count":count,"sum":sum.normalize().to_string(),"min":min.to_string(),"max":max.to_string(),"mean":mean.normalize().to_string()}),
    )
}

fn check_schema(args: &Value) -> Result<Value, String> {
    let schema = &args["schema"];
    if schema.to_string().len() > 16384 {
        return Err("Schema exceeds 16 KiB".into());
    }
    // File and HTTP resolvers are disabled in Cargo.toml.
    let validator = jsonschema::options()
        .with_pattern_options(jsonschema::PatternOptions::regex().size_limit(1024 * 1024))
        .build(schema)
        .map_err(|_| "Invalid or unsupported schema")?;
    let errors=validator.iter_errors(&args["instance"]).take(10).map(|e|json!({"instance":e.instance_path().to_string(),"schema":e.schema_path().to_string()})).collect::<Vec<_>>();
    Ok(json!({"valid":errors.is_empty(),"errors":errors}))
}

fn html(source: &str, selector: &str) -> Result<Value, String> {
    let document = scraper::Html::parse_document(source);
    let selector = scraper::Selector::parse(selector).map_err(|_| "Invalid CSS selector")?;
    let mut results = vec![];
    let mut bytes = 0;
    for element in document.select(&selector) {
        let text = element.text().collect::<String>();
        let href = element.value().attr("href");
        bytes += text.len() + href.map_or(0, str::len);
        if bytes > OUTPUT_LIMIT || results.len() >= 500 {
            return Err("Too many results. Narrow the CSS selector".into());
        }
        results.push(json!({"text":text,"href":href}));
    }
    Ok(json!({"matches":results}))
}

pub(super) fn execute(
    ws: &WorkspaceRoot,
    meta: &ToolMetadata,
    args: Value,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    validate(meta, &args)?;
    if cancel.is_cancelled() {
        return Err("Operation aborted".into());
    }
    let path = args["path"].as_str().unwrap_or_default();
    let value = match meta.name.as_str() {
        "calculator" => calculate(&args)?,
        "csv_aggregate" => aggregate(&load(ws, path)?, args["column"].as_str().unwrap(), cancel)?,
        "json_schema" => check_schema(&args)?,
        "citation_check" => {
            let source = String::from_utf8(load(ws, path)?).map_err(err)?;
            let quote = args["quote"].as_str().unwrap();
            if quote.trim().is_empty() {
                return Err("Blank citation".into());
            }
            let offset = source.find(quote);
            let line = offset.map(|i| source[..i].bytes().filter(|b| *b == b'\n').count() + 1);
            json!({"found":offset.is_some(),"byte_offset":offset,"line":line})
        }
        "html_extract" => html(
            &String::from_utf8(load(ws, path)?).map_err(err)?,
            args["selector"].as_str().unwrap(),
        )?,
        #[cfg(feature = "documents")]
        name @ ("document_inspect"
        | "document_render"
        | "vision_extract"
        | "vision_analyze"
        | "chart_extract"
        | "spreadsheet_recalculate"
        | "spreadsheet_validate") => {
            let data = load(ws, path)?;
            let fmt = crate::documents::inspector::format(path, &data)?;
            match name {
                "document_inspect" => {
                    json!({"format":fmt,"bytes":data.len(),"sha256":crate::achl::sha256_hex(&data)})
                }
                "spreadsheet_recalculate" | "spreadsheet_validate" if fmt == "xlsx" => {
                    crate::documents::spreadsheet::calculate(&data, args["sheet"].as_str(), cancel)?
                }
                "spreadsheet_recalculate" | "spreadsheet_validate" => {
                    return Err("Expected spreadsheet".into());
                }
                _ => {
                    return crate::documents::renderer::render(
                        &data,
                        fmt,
                        args["page"].as_u64().unwrap_or(1),
                        cancel,
                    );
                }
            }
        }
        #[cfg(feature = "documents")]
        name => super::documents::execute(ws, name, path, &args, cancel)?,
        #[cfg(not(feature = "documents"))]
        _ => return Err("Unsupported tool".into()),
    };
    let text = value.to_string();
    if text.len() > OUTPUT_LIMIT {
        return Err("Result exceeds 64 KiB".into());
    }
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Fields::new(),
        }],
        details: Value::Null,
        terminate: None,
        metadata: Fields::new(),
    })
}
