//! Only authorized, unchanged observations may enter review.
use super::{claims::segments, repair::Failure, semantic::Review};
use crate::{
    agent::types::{AgentToolResult, Block, Fields},
    tools::path::WorkspaceRoot,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};
pub(crate) fn input_files(task: &str) -> BTreeSet<String> {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)"([^"\n]+\.[a-z]\w*)"|[\w./\\-]+\.(?:txt|md|csv|tsv|png|jpe?g|pptx|pdf|docx|xlsx|json|html?|py|rs|js|ts|xml|log)\b|\b(?:write|save|create|produce|generate|export|output|into|ghi|tạo|xuất|read|đọc|from|input|using|compare|review|verify|nguồn|từ)\b"#).unwrap()
    });
    let mut files = BTreeSet::new();
    for line in segments(task) {
        let mut output = false;
        for cap in TOKENS.captures_iter(line) {
            let token = cap.get(1).unwrap_or(cap.get(0).unwrap()).as_str();
            if token.contains('.') {
                if !output {
                    files.insert(normalize(token));
                }
            } else {
                output = matches!(
                    token.to_lowercase().as_str(),
                    "write"
                        | "save"
                        | "create"
                        | "produce"
                        | "generate"
                        | "export"
                        | "output"
                        | "into"
                        | "ghi"
                        | "tạo"
                        | "xuất"
                );
            }
        }
    }
    files
}
fn normalize(path: &str) -> String {
    path.replace('\\', "/").trim_start_matches("./").to_owned()
}
fn digest(ws: &WorkspaceRoot, path: &str) -> Option<String> {
    let target = ws.resolve_existing(path).ok()?;
    let bytes = crate::achl::read_regular_bounded(&target, 8 * 1024 * 1024).ok()?;
    Some(crate::achl::sha256_hex(&bytes))
}

// Keep source indices stable across partitions. Split only on complete
// lines so an omitted qualifier cannot turn part of a line into evidence.
pub(super) fn partitions(sources: &[String]) -> Result<Vec<Vec<&str>>, Failure> {
    let mut empty = vec![""; sources.len()];
    empty[0] = &sources[0];
    let mut groups = vec![];
    let mut group = empty.clone();
    let capacity = 32000 - sources[0].len();
    let mut remaining = capacity;
    for (id, source) in sources.iter().enumerate().skip(1) {
        let mut rest = source.as_str();
        while !rest.is_empty() {
            let len = if rest.len() <= remaining {
                rest.len()
            } else {
                rest[..rest.floor_char_boundary(remaining)]
                    .rfind('\n')
                    .map_or(0, |i| i + 1)
            };
            if len == 0 && remaining == capacity {
                return Err(Failure::global("EVIDENCE_LIMIT"));
            }
            group[id] = &rest[..len];
            rest = &rest[len..];
            remaining -= len;
            if !rest.is_empty() {
                groups.push(group);
                group = empty.clone();
                remaining = capacity;
            }
        }
    }
    groups.push(group);
    Ok(groups)
}

pub(crate) fn source_tool(name: &str) -> bool {
    matches!(
        name,
        "vision_extract"
            | "vision_analyze"
            | "chart_extract"
            | "spreadsheet_recalculate"
            | "spreadsheet_validate"
            | "read"
            | "xlsx_read"
            | "pdf_extract"
            | "docx_read"
            | "csv_aggregate"
            | "html_extract"
    )
}
impl Review {
    pub fn begin(&mut self, ws: &WorkspaceRoot, name: &str, args: &Fields) {
        self.pending = None;
        if source_tool(name)
            && let Some(path) = args.get("path").and_then(|v| v.as_str())
        {
            self.pending = digest(ws, path);
        }
    }
    pub(super) fn validate_sources(
        &self,
        ws: &WorkspaceRoot,
        written: &BTreeMap<String, String>,
    ) -> Result<(), Failure> {
        if self.changed
            || self.observed.iter().any(|(path, hash)| {
                digest(ws, path).as_ref() != Some(hash)
                    || written
                        .keys()
                        .any(|w| ws.resolve_existing(w).ok() == ws.resolve_existing(path).ok())
            })
        {
            return Err(Failure::global("SOURCE_CHANGED"));
        }
        if self
            .required
            .iter()
            .any(|path| !self.observed.contains_key(path))
        {
            return Err(Failure::global("MISSING_SOURCE"));
        }
        if !self.pages.is_empty() || self.missing_sheets.values().any(|set| !set.is_empty()) {
            return Err(Failure::global("INCOMPLETE_SOURCE"));
        }
        Ok(())
    }
    pub fn set_task(&mut self, task: &str, contract: crate::adaptive::task_spec::TaskContract) {
        self.programs = contract.programs;
        self.needs_reviewer = contract.review;
        self.required = contract.required_sources;
        self.origins.push("task".into());
        if task.trim().is_empty() || task.len() > 12000 {
            self.overflow = true;
        } else {
            self.graph.observe(0, task);
            self.sources.push(task.to_owned());
        }
    }

    pub fn observe(
        &mut self,
        ws: &WorkspaceRoot,
        name: &str,
        args: &Fields,
        result: &AgentToolResult,
    ) {
        if self.sources.len() >= 17 {
            self.overflow = true;
            return;
        }
        if self.overflow || result.details["isDirectory"] == true || name == "citation_check" {
            return;
        }
        let [Block::Text { text, .. }] = result.content.as_slice() else {
            self.overflow = true;
            return;
        };
        let mut body = text.clone();
        let mut origin = name.to_owned();
        if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
            let path = normalize(path);
            let Some(hash) = self.pending.take() else {
                self.overflow = true;
                return;
            };
            if digest(ws, &path).as_ref() != Some(&hash)
                || self.observed.get(&path).is_some_and(|old| old != &hash)
            {
                self.changed = true;
                return;
            }
            origin = if self.required.contains(&path) {
                path.clone()
            } else {
                format!("observation-{}", self.sources.len())
            };
            if name == "read" {
                let start = result.details["startLine"].as_u64().unwrap_or_default() as usize;
                let end = result.details["endLine"].as_u64().unwrap_or_default() as usize;
                if start != self.pages.get(&path).copied().unwrap_or(1)
                    || text.contains("... (line truncated to ")
                {
                    self.overflow = true;
                    return;
                }
                if result.details["truncated"] == true {
                    self.pages.insert(path.clone(), end + 1);
                } else {
                    self.pages.remove(&path);
                }
                body = text
                    .lines()
                    .skip(3)
                    .take(end.saturating_add(1).saturating_sub(start))
                    .filter_map(|line| line.split_once(": ").map(|(_, v)| v))
                    .collect::<Vec<_>>()
                    .join("\n");
            } else if matches!(name, "vision_extract" | "vision_analyze" | "chart_extract") {
                let page = result.details["page"].as_u64().unwrap_or(0) as usize;
                let count = result.details["pages"].as_u64().unwrap_or(0) as usize;
                if page != self.pages.get(&path).copied().unwrap_or(1) || page > count {
                    self.overflow = true;
                    return;
                }
                if page < count {
                    self.pages.insert(path.clone(), page + 1);
                } else {
                    self.pages.remove(&path);
                }
            } else if matches!(
                name,
                "pdf_extract"
                    | "xlsx_read"
                    | "docx_read"
                    | "spreadsheet_validate"
                    | "spreadsheet_recalculate"
            ) {
                let data = serde_json::from_str::<serde_json::Value>(text).unwrap_or_default();
                if name == "docx_read" {
                    body = data["paragraphs"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                } else if name == "pdf_extract" {
                    body = data["text"].as_str().unwrap_or_default().to_string();
                } else if let (Some(all), Some(sheet)) =
                    (data["sheets"].as_array(), data["sheet"].as_str())
                {
                    self.missing_sheets
                        .entry(path.clone())
                        .or_insert_with(|| {
                            all.iter()
                                .filter_map(|v| v.as_str().map(String::from))
                                .collect()
                        })
                        .remove(sheet);
                } else {
                    self.overflow = true;
                    return;
                }
            }
            if !body.trim().is_empty() {
                if name == "read" {
                    let prior = self.documents.remove(&path);
                    let full = if result.details["startLine"] == 1 {
                        body.clone()
                    } else {
                        format!(
                            "{}\n{}",
                            prior.as_ref().and_then(|v| v.as_str()).unwrap_or_default(),
                            body
                        )
                    };
                    let value = if self.pages.contains_key(&path) {
                        Some(serde_json::Value::String(full))
                    } else {
                        document(&path, &full)
                    };
                    if let Some(value) = value {
                        self.documents.insert(path.clone(), value);
                    }
                } else if let Ok(data) = serde_json::from_str::<serde_json::Value>(text) {
                    if matches!(
                        name,
                        "xlsx_read" | "spreadsheet_validate" | "spreadsheet_recalculate"
                    ) {
                        let sheet = data["sheet"].as_str().unwrap_or_default().to_owned();
                        self.documents
                            .entry(path.clone())
                            .or_insert_with(|| serde_json::json!({}))[sheet] = data;
                    } else {
                        self.documents.insert(path.clone(), data);
                    }
                }
                self.observed.insert(path, hash);
            }
        }
        if body.trim().is_empty()
            || self
                .sources
                .iter()
                .zip(&self.origins)
                .skip(1)
                .any(|(s, o)| s == &body && o == &origin)
        {
            return;
        }
        if self.sources.len() >= 17
            || self.sources.iter().map(String::len).sum::<usize>() + body.len() > 96000
        {
            self.overflow = true;
            return;
        }
        self.graph.observe(self.sources.len(), &body);
        self.sources.push(body);
        self.origins.push(origin);
    }
}

use serde_json::{Value as V, json};
pub fn document(path: &str, body: &str) -> Option<V> {
    match path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("json") => {
            crate::achl::reject_duplicate_json_keys(body.as_bytes()).ok()?;
            serde_json::from_str(body).ok()
        }
        Some("csv" | "tsv") => {
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(if path.to_lowercase().ends_with(".tsv") {
                    b'\t'
                } else {
                    b','
                })
                .trim(csv::Trim::All)
                .from_reader(body.as_bytes());
            let headers = reader.headers().ok()?.clone();
            if headers.len() > 128
                || headers.iter().any(str::is_empty)
                || headers.iter().collect::<BTreeSet<_>>().len() != headers.len()
            {
                return None;
            }
            let mut rows = vec![];
            let mut size = 0;
            for record in reader.records() {
                let record = record.ok()?;
                let mut row = serde_json::Map::new();
                for (field, value) in headers.iter().zip(&record) {
                    size += field.len() + value.len() + 6;
                    if size > 256000 || rows.len() >= 4096 {
                        return None;
                    }
                    row.insert(field.into(), V::String(value.into()));
                }
                rows.push(V::Object(row))
            }
            Some(V::Array(rows))
        }
        _ => Some(json!(body)),
    }
}

pub(crate) const MAX_ARTIFACT_BYTES: u64 = 8 * 1024 * 1024;

/// Returns `true` iff `bytes.len() as u64 == length`, `sha256` is valid 64-char ASCII hex,
/// and `crate::achl::sha256_hex(bytes)` equals `sha256` (case-insensitive).
pub fn receipt_matches(bytes: &[u8], sha256: &str, length: u64) -> bool {
    bytes.len() as u64 == length
        && sha256.len() == 64
        && sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && crate::achl::sha256_hex(bytes).eq_ignore_ascii_case(sha256)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExtractionCoverage {
    pub sheets: BTreeSet<String>,
    pub total_sheets: BTreeSet<String>,
    pub cell_refs: BTreeSet<String>,
    pub pages: BTreeSet<u64>,
    pub total_pages: Option<u64>,
    pub cells: usize,
    pub formulas: usize,
    pub paragraphs: usize,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ArtifactReceipt {
    pub path: String,
    pub run_id: String,
    pub sha256: String,
    pub length: u64,
    pub validator: String,
    pub extraction_coverage: ExtractionCoverage,
}

pub(crate) fn normalize_artifact_path(path: &str) -> String {
    normalize(path)
}

pub(crate) fn artifact_format(path: &str) -> Option<String> {
    path.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
}

pub(crate) fn is_host_validated_office_or_pdf(path: &str) -> bool {
    matches!(
        artifact_format(path).as_deref(),
        Some("xlsx" | "docx" | "pptx" | "pdf")
    )
}

pub(crate) fn is_host_validator(validator: &str) -> bool {
    !validator.trim().is_empty()
}

pub(crate) fn reopen_workspace_artifact(
    ws: &WorkspaceRoot,
    path: &str,
    max_bytes: u64,
) -> Result<Vec<u8>, &'static str> {
    let norm = normalize(path);
    let rel = crate::achl::validate_relative_path(&norm).map_err(|_| "UNVERIFIABLE_ARTIFACT")?;
    let root_meta = std::fs::symlink_metadata(ws.root()).map_err(|_| "UNVERIFIABLE_ARTIFACT")?;
    if crate::achl::is_symlink_or_reparse(&root_meta) {
        return Err("UNVERIFIABLE_ARTIFACT");
    }
    let walked =
        crate::achl::walk_and_check_no_links(ws.root(), &rel).map_err(|_| "UNVERIFIABLE_ARTIFACT")?;
    let _resolved = ws
        .resolve_existing(&rel)
        .map_err(|_| "UNVERIFIABLE_ARTIFACT")?;
    crate::achl::read_regular_bounded(&walked, max_bytes).map_err(|_| "UNVERIFIABLE_ARTIFACT")
}

pub(crate) fn reopen_verified_artifact(
    ws: &WorkspaceRoot,
    receipt: &ArtifactReceipt,
    max_bytes: u64,
) -> Result<Vec<u8>, &'static str> {
    let bytes = reopen_workspace_artifact(ws, &receipt.path, max_bytes)?;
    if !receipt_matches(&bytes, &receipt.sha256, receipt.length) {
        return Err("UNVERIFIABLE_ARTIFACT");
    }
    Ok(bytes)
}

fn col_row_to_a1(row_1based: u64, col_1based: u64) -> Option<String> {
    if row_1based == 0 || col_1based == 0 {
        return None;
    }
    let mut n = col_1based;
    let mut col = Vec::new();
    while n > 0 {
        n -= 1;
        col.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    col.reverse();
    let mut out: String = col.into_iter().collect();
    out.push_str(&row_1based.to_string());
    Some(out)
}

fn has_sheet_ci(sheets: &BTreeSet<String>, target: &str) -> bool {
    sheets.iter().any(|s| s.eq_ignore_ascii_case(target))
}

impl ExtractionCoverage {
    pub(crate) fn record_extraction(&mut self, name: &str, result: &AgentToolResult) -> bool {
        let parsed = if !result.details.is_null() && result.details.is_object() {
            Some(result.details.clone())
        } else if let [Block::Text { text, .. }] = result.content.as_slice() {
            serde_json::from_str::<serde_json::Value>(text).ok()
        } else {
            None
        };
        match name {
            "xlsx_read" | "spreadsheet_validate" | "spreadsheet_recalculate" => {
                let Some(data) = parsed else {
                    return false;
                };
                let Some(sheet) = data["sheet"].as_str().filter(|s| !s.trim().is_empty()) else {
                    return false;
                };
                if let Some(all) = data["sheets"].as_array() {
                    for s in all.iter().filter_map(|v| v.as_str()) {
                        if !s.trim().is_empty() {
                            self.total_sheets.insert(s.to_owned());
                        }
                    }
                }
                self.sheets.insert(sheet.to_owned());
                let sheet_upper = sheet.to_ascii_uppercase();
                if let Some(cells) = data["cells"].as_array() {
                    self.cells = self.cells.saturating_add(cells.len());
                    for cell in cells {
                        if let (Some(r), Some(c)) =
                            (cell["row"].as_u64(), cell["column"].as_u64())
                            && let Some(a1) = col_row_to_a1(r, c)
                        {
                            self.cell_refs.insert(format!("{sheet_upper}!{a1}"));
                            self.cell_refs.insert(a1);
                        }
                    }
                }
                if let Some(formulas) = data["formulas"].as_array() {
                    self.formulas = self.formulas.saturating_add(formulas.len());
                    for f in formulas {
                        if let (Some(r), Some(c)) = (f["row"].as_u64(), f["column"].as_u64())
                            && let Some(a1) = col_row_to_a1(r, c)
                        {
                            self.cell_refs.insert(format!("{sheet_upper}!{a1}"));
                            self.cell_refs.insert(a1);
                        }
                    }
                }
                self.complete = !self.sheets.is_empty()
                    && (self.total_sheets.is_empty()
                        || self
                            .total_sheets
                            .iter()
                            .all(|t| has_sheet_ci(&self.sheets, t)));
                true
            }
            "docx_read" => {
                let Some(data) = parsed else {
                    return false;
                };
                let Some(paragraphs) = data["paragraphs"].as_array() else {
                    return false;
                };
                self.paragraphs = paragraphs.len();
                self.complete = true;
                true
            }
            "pdf_extract" => {
                let Some(data) = parsed else {
                    return false;
                };
                let Some(pages) = data["pages"].as_array() else {
                    return false;
                };
                for p in pages {
                    if let Some(num) = p["page"].as_u64() {
                        self.pages.insert(num);
                    }
                }
                if let Some(total) = data["pageCount"].as_u64().or_else(|| data["totalPages"].as_u64()) {
                    self.total_pages = Some(total);
                    self.complete = !self.pages.is_empty() && (1..=total).all(|p| self.pages.contains(&p));
                } else {
                    self.total_pages = Some(self.pages.len() as u64);
                    self.complete = !self.pages.is_empty();
                }
                true
            }
            "vision_extract" | "vision_analyze" | "chart_extract" => {
                let page = result.details["page"].as_u64().unwrap_or(0);
                let count = result.details["pages"].as_u64().unwrap_or(0);
                if page == 0 || count == 0 || page > count {
                    return false;
                }
                self.pages.insert(page);
                self.total_pages = Some(count);
                self.complete = (1..=count).all(|p| self.pages.contains(&p));
                true
            }
            "read" => {
                self.complete = result.details["truncated"] != true;
                true
            }
            _ => false,
        }
    }

    pub(crate) fn has_extraction(&self, fmt: &str) -> bool {
        match fmt {
            "xlsx" => {
                self.complete
                    && !self.sheets.is_empty()
                    && self.cells > 0
                    && (self.total_sheets.is_empty()
                        || self
                            .total_sheets
                            .iter()
                            .all(|t| has_sheet_ci(&self.sheets, t)))
            }
            "pdf" => self.complete && !self.pages.is_empty(),
            "docx" => self.complete && self.paragraphs > 0,
            "pptx" => self.complete && (!self.pages.is_empty() || self.paragraphs > 0),
            _ => self.complete,
        }
    }

    pub(crate) fn covers_claims(&self, fmt: &str, claims: &[&str]) -> bool {
        static SHEET_CELL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"([A-Za-z0-9_]+)!([A-Z]{1,3}[1-9][0-9]*)\b").unwrap());
        static EXPLICIT_CELL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(?:cell|ô)\s+([A-Z]{1,3}[1-9][0-9]*)\b").unwrap());
        static FORMULA_CALL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)(?:=[A-Z_][A-Z0-9_.]*\s*\(|\bformula\b)").unwrap());
        static PAGE_REF: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(?:page|trang)\s+([1-9][0-9]*)\b").unwrap());

        if !self.has_extraction(fmt) {
            return false;
        }
        match fmt {
            "xlsx" => {
                for claim in claims {
                    for cap in SHEET_CELL.captures_iter(claim) {
                        let sheet = &cap[1];
                        let cell = cap[2].to_ascii_uppercase();
                        if !has_sheet_ci(&self.sheets, sheet) {
                            return false;
                        }
                        let qualified = format!("{}!{cell}", sheet.to_ascii_uppercase());
                        if !self.cell_refs.contains(&qualified) {
                            return false;
                        }
                    }
                    for cap in EXPLICIT_CELL.captures_iter(claim) {
                        let cell = cap[1].to_ascii_uppercase();
                        if !self.cell_refs.contains(&cell) {
                            return false;
                        }
                    }
                    if FORMULA_CALL.is_match(claim) && self.formulas == 0 {
                        return false;
                    }
                }
                true
            }
            "pdf" | "pptx" => {
                for claim in claims {
                    for cap in PAGE_REF.captures_iter(claim) {
                        let Ok(page) = cap[1].parse::<u64>() else {
                            return false;
                        };
                        if !self.pages.contains(&page) {
                            return false;
                        }
                    }
                }
                true
            }
            _ => true,
        }
    }
}

pub(crate) fn receipt_covers_claims(receipt: &ArtifactReceipt, claims: &[&str]) -> bool {
    let Some(fmt) = artifact_format(&receipt.path) else {
        return false;
    };
    receipt.extraction_coverage.covers_claims(&fmt, claims)
}

pub(super) fn fact_count(path: &str, data: &V) -> usize {
    match path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "xlsx" => data
            .as_object()
            .into_iter()
            .flat_map(|s| s.values())
            .filter_map(|s| s["cells"].as_array())
            .map(Vec::len)
            .sum(),
        "docx" => data["paragraphs"].as_array().map_or(0, Vec::len),
        "pdf" => data["pages"].as_array().map_or(0, Vec::len),
        _ => match data {
            V::Array(rows) => rows
                .iter()
                .map(|r| r.as_object().map_or(1, |v| v.len()))
                .sum(),
            V::Object(o) => o.len(),
            V::String(s) => s
                .lines()
                .filter(|l| super::consistency::fact(&l.to_lowercase()).is_some())
                .count(),
            _ => 1,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_matches_validates_length_hex_and_digest() {
        let bytes = b"hello artifact";
        let sha = crate::achl::sha256_hex(bytes);
        assert!(receipt_matches(bytes, &sha, bytes.len() as u64));
        assert!(receipt_matches(bytes, &sha.to_ascii_uppercase(), bytes.len() as u64));
        assert!(!receipt_matches(bytes, &sha, bytes.len() as u64 + 1));
        assert!(!receipt_matches(bytes, &sha[..63], bytes.len() as u64));
        let bad_hex = format!("z{}", &sha[1..]);
        assert!(!receipt_matches(bytes, &bad_hex, bytes.len() as u64));
        assert!(!receipt_matches(b"tampered bytes", &sha, bytes.len() as u64));
    }

    #[test]
    fn reopen_verified_artifact_rejects_traversal_and_mismatch() {
        let dir = std::env::temp_dir().join(format!("rla-receipt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let data = b"binary-content";
        let file = dir.join("out.xlsx");
        std::fs::write(&file, data).unwrap();
        let ws = WorkspaceRoot::new(&dir, true).unwrap();
        let receipt = ArtifactReceipt {
            path: "out.xlsx".into(),
            run_id: "run-1".into(),
            sha256: crate::achl::sha256_hex(data),
            length: data.len() as u64,
            validator: "xlsx_write".into(),
            extraction_coverage: ExtractionCoverage::default(),
        };
        assert_eq!(
            reopen_verified_artifact(&ws, &receipt, MAX_ARTIFACT_BYTES).unwrap(),
            data
        );
        let traversal = ArtifactReceipt {
            path: "../outside.xlsx".into(),
            ..receipt.clone()
        };
        assert_eq!(
            reopen_verified_artifact(&ws, &traversal, MAX_ARTIFACT_BYTES),
            Err("UNVERIFIABLE_ARTIFACT")
        );
        std::fs::write(&file, b"replaced-bytes").unwrap();
        assert_eq!(
            reopen_verified_artifact(&ws, &receipt, MAX_ARTIFACT_BYTES),
            Err("UNVERIFIABLE_ARTIFACT")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extraction_coverage_gates_sheets_cells_and_formulas() {
        let mut cov = ExtractionCoverage::default();
        assert!(!cov.covers_claims("xlsx", &["Sheet1 total 5"]));
        let details = json!({
            "sheet": "Sheet1",
            "sheets": ["Sheet1", "Sheet2"],
            "cells": [{"row": 1, "column": 1, "value": "2"}, {"row": 3, "column": 1, "value": "5"}],
            "formulas": []
        });
        let res = AgentToolResult {
            content: vec![Block::Text {
                text: details.to_string(),
                metadata: Default::default(),
            }],
            details,
            terminate: None,
            metadata: Default::default(),
        };
        assert!(cov.record_extraction("xlsx_read", &res));
        // Sheet2 is not yet extracted.
        assert!(!cov.covers_claims("xlsx", &["Sheet1 total 5"]));

        let details2 = json!({
            "sheet": "Sheet2",
            "sheets": ["Sheet1", "Sheet2"],
            "cells": [{"row": 1, "column": 1, "value": "9"}],
            "formulas": []
        });
        let res2 = AgentToolResult {
            content: vec![Block::Text {
                text: details2.to_string(),
                metadata: Default::default(),
            }],
            details: details2,
            terminate: None,
            metadata: Default::default(),
        };
        assert!(cov.record_extraction("xlsx_read", &res2));
        assert!(cov.covers_claims("xlsx", &["Sheet1!A3 equals 5"]));
        assert!(!cov.covers_claims("xlsx", &["Sheet1!Z99 equals 5"]));
        assert!(!cov.covers_claims("xlsx", &["Sheet1!A3 formula =SUM(A1:A2) equals 5"]));

        cov.formulas = 1;
        assert!(cov.covers_claims("xlsx", &["Sheet1!A3 formula =SUM(A1:A2) equals 5"]));
    }
}
