//! Local routing uses only the request, catalog and operator-provided model metadata.
use super::{Adaptive, normalize};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub(super) fn requested_call(input: &str) -> Option<String> {
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i:\b(?:compute|evaluate|calculate)(?: the (?:integer|value) returned by)?)\s+([a-zA-Z_]\w*\(-?\d+\))(?:[.?]|$)"
    ).unwrap()
    });
    let mut matches = REQUEST.captures_iter(input);
    let call = matches.next()?[1].to_owned();
    matches.next().is_none().then_some(call)
}

/// Verify a direct call to a pure, single-parameter integer expression. No Python
/// execution, imports, lookups, or partial matches on compound statements.
pub(super) fn inline_integer_call(input: &str) -> Option<i128> {
    static CALL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i:\bcompute)\s+([a-zA-Z_]\w*)\((-?\d+)\)\s+(?:where|given)\s+def\s+([a-zA-Z_]\w*)\(([a-zA-Z_]\w*)\):\s*return[ \t]+([a-zA-Z_0-9+* \t-]+)(?:\.(?:\s|$)|$)"
    ).unwrap()
    });
    if input.len() > 4096 || input.matches("def ").count() != 1 {
        return None;
    }
    let m = CALL.captures(input)?;
    if m[1] != m[3] {
        return None;
    }
    let argument = m[2].parse::<i128>().ok()?;
    let mut rest = m[5].trim();
    let mut sum = 0i128;
    let mut product = 1i128;
    while !rest.is_empty() {
        let end = rest.find(['+', '-', '*']).unwrap_or(rest.len());
        let term = rest[..end].trim();
        let value = if term == &m[4] {
            argument
        } else if term.bytes().all(|b| b.is_ascii_digit())
            && !(term.len() > 1 && term.starts_with('0'))
        {
            term.parse::<i128>().ok()?
        } else {
            return None;
        };
        product = product.checked_mul(value)?;
        if end == rest.len() {
            return sum.checked_add(product);
        }
        let op = rest.as_bytes()[end];
        if op != b'*' {
            sum = sum.checked_add(product)?;
            product = if op == b'-' { -1 } else { 1 };
        }
        rest = rest[end + 1..].trim_start();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::inline_integer_call as check;
    #[test]
    fn evaluate_only_complete_arithmetic_calls() {
        assert_eq!(
            check("Compute square(-2) given def square(t): return t*t + 7 - 2*t."),
            Some(15)
        );
        assert_eq!(
            check("Compute g(4) where def g(y): return 2*y-20."),
            Some(-12)
        );
        for expr in [
            "x**2",
            "x/3",
            "x + other",
            "x*3.14",
            "run(x)",
            "x; print(1)",
            "x-",
            "x*99999999999999999999999999999999999999",
        ] {
            assert_eq!(
                check(&format!("Compute f(5) where def f(x): return {expr}.")),
                None
            );
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Profile {
    pub max_visible: Option<usize>,
    pub response_reserve: Option<u64>,
    pub observation_reserve: Option<u64>,
    pub compact: Option<bool>,
    pub ascii_chars_per_token: Option<u64>,
    pub non_ascii_tokens_per_char: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub family: String,
    pub secondary: Vec<String>,
    pub confidence: u8,
    pub intent: String,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub capabilities: Vec<String>,
    pub complexity: String,
    pub language: String,
}

impl Adaptive {
    pub fn analyze(&self, input: &str) -> Analysis {
        let query = format!(" {} ", normalize(input));
        let has = |term: &str| query.contains(&format!(" {} ", normalize(term)));
        let lang = if input.chars().any(|c| {
            matches!(
                c,
                'đ' | 'Đ' | 'ă' | 'Ă' | 'ư' | 'Ư' | 'ơ' | 'Ơ' | '\u{1ea0}'..='\u{1ef9}'
            )
        }) || ["và", "tính", "đọc", "kiểm", "hãy", "xuất", "tạo", "tổng"]
            .iter()
            .any(|s| has(s))
        {
            "vi"
        } else {
            "en"
        };
        let mut scores: Vec<_> = self
            .catalog
            .iter()
            .map(|(name, w)| {
                let score = w
                    .signals
                    .iter()
                    .filter(|s| has(s))
                    .map(|s| normalize(s))
                    .collect::<BTreeSet<_>>()
                    .iter()
                    .map(|s| s.split_whitespace().count().min(3))
                    .sum::<usize>();
                (score, name)
            })
            .filter(|(score, _)| *score > 0)
            .collect();
        scores.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let top = scores.first().map_or(0, |p| p.0);
        let tied = top == 0 || scores.get(1).is_some_and(|p| p.0 == top);
        let family = if self.mode != "auto" {
            self.mode.clone()
        } else if tied {
            "general".into()
        } else {
            scores[0].1.clone()
        };
        let confidence = if self.mode != "auto" {
            100
        } else if tied {
            0
        } else {
            (100 * top / scores.iter().map(|p| p.0).sum::<usize>()) as u8
        };
        let secondary = scores
            .iter()
            .filter(|(_, name)| **name != family)
            .map(|(_, n)| (*n).clone())
            .collect::<Vec<_>>();
        let mut inputs = BTreeSet::new();
        let mut outputs = BTreeSet::new();
        let mut caps = BTreeSet::new();
        let mut writing = false;
        // Vietnamese "trích xuất" means extract, whereas standalone "xuất" means export.
        let formats = query.replace(" trích xuất ", " extract ");
        for word in formats.split_whitespace() {
            match word {
                "read" | "đọc" | "from" | "input" | "nguồn" | "extract" | "từ" => {
                    writing = false
                }
                "write" | "generate" | "create" | "save" | "output" | "export" | "xuất" | "tạo"
                | "ghi" | "sang" | "into" => writing = true,
                _ => {}
            }
            let (format, tool) = match word {
                "xlsx" | "excel" => ("xlsx", if writing { "xlsx_write" } else { "xlsx_read" }),
                "docx" | "word" => ("docx", if writing { "docx_write" } else { "read" }),
                "csv" => ("csv", if writing { "write" } else { "csv_aggregate" }),
                "pdf" => ("pdf", if writing { "write" } else { "pdf_extract" }),
                "json" => ("json", "json_schema"),
                "html" => ("html", if writing { "write" } else { "html_extract" }),
                _ => continue,
            };
            if writing {
                outputs.insert(format.to_owned());
            } else {
                inputs.insert(format.to_owned());
            }
            caps.insert(tool.to_owned());
        }
        for (cap, terms) in [
            (
                "calculator",
                &[
                    "calculate",
                    "compute",
                    "tính",
                    "total",
                    "tổng",
                    "sum",
                    "reconcile",
                ][..],
            ),
            (
                "citation_check",
                &["citation", "cite", "trích dẫn", "điều khoản", "pinpoint"],
            ),
            ("web_fetch", &["website", "url", "trang web"]),
            ("grep", &["search", "tìm kiếm", "locate"]),
            ("edit", &["fix", "sửa", "refactor"]),
        ] {
            if terms.iter().any(|s| has(s)) {
                caps.insert(cap.into());
            }
        }
        let intent = if !inputs.is_empty() && !outputs.is_empty() {
            "transform"
        } else if !outputs.is_empty() {
            "generate"
        } else if ["check", "verify", "kiểm tra", "đối chiếu"]
            .iter()
            .any(|s| has(s))
        {
            "verify"
        } else if caps.contains("edit") {
            "modify"
        } else if ["extract", "trích xuất"].iter().any(|s| has(s)) {
            "extract"
        } else {
            "analyze"
        };
        let complexity = match caps.len() + secondary.len() + outputs.len() {
            0 | 1 => "low",
            2 | 3 => "medium",
            _ => "high",
        };
        Analysis {
            family,
            secondary,
            confidence,
            intent: intent.into(),
            inputs: inputs.into_iter().collect(),
            outputs: outputs.into_iter().collect(),
            capabilities: caps.into_iter().collect(),
            complexity: complexity.into(),
            language: lang.into(),
        }
    }
}
