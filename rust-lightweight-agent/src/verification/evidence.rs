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
