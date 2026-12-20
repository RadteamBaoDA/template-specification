//! Local response contracts for text, scalar integers and JSON.
use super::Plan;
use crate::agent::types::Block;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Contract {
    #[serde(skip)]
    Text,
    #[serde(skip)]
    Integer,
    JsonObject,
    IntegerAnswer,
}

impl Contract {
    pub fn infer(input: &str, json: bool, matches: &impl Fn(&str) -> bool) -> Self {
        if json {
            if requests_integer_answer(input) {
                Self::IntegerAnswer
            } else {
                Self::JsonObject
            }
        } else if [
            "return only the signed integer",
            "return only an integer",
            "reply with only an integer",
            "chỉ trả về số nguyên",
        ]
        .iter()
        .any(|s| matches(s))
        {
            Self::Integer
        } else {
            Self::Text
        }
    }
}

fn requests_integer_answer(input: &str) -> bool {
    static SHAPE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"\{\s*"answer"\s*:\s*(?:N|<integer>|integer)\s*\}"#).unwrap()
    });
    SHAPE.is_match(input)
}

#[derive(Clone, Debug)]
pub(super) struct SourceCall {
    pub path: String,
    call: String,
}

impl SourceCall {
    pub fn parse(input: &str) -> Option<Self> {
        static PATH: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r#"(?i:\bread(?:\s+on)?)\s+['"\x60]?([\w./-]+\.\w+)['"\x60]?(?:[.?!,;]|\s|$)"#,
            )
            .unwrap()
        });
        let mut paths = PATH.captures_iter(input);
        let path = crate::achl::validate_relative_path(paths.next()?.get(1)?.as_str()).ok()?;
        if paths.next().is_some() {
            return None;
        }
        Some(Self {
            path,
            call: requested_call(input)?,
        })
    }
}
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ResponseError {
    Format(&'static str),
    Mismatch,
}

impl ResponseError {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::Format(reason) => reason,
            Self::Mismatch => "integer disagrees with checked source",
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct ReadEvidence {
    pub digest: String,
    pub value: Option<i128>,
}

impl Plan {
    /// Use only complete, numbered text already delivered by an authorized read.
    /// Never reopen a path or run source supplied by a task.
    pub(super) fn check_read(
        &self,
        result: &crate::agent::types::AgentToolResult,
    ) -> Option<ReadEvidence> {
        let binding = self.source_call.as_ref()?;
        let call = &binding.call;
        if result.details["truncated"] != false || result.details["startLine"] != 1 {
            return None;
        }
        let [Block::Text { text, .. }] = result.content.as_slice() else {
            return None;
        };
        let body = text.strip_prefix(&format!(
            "<path>{}</path>\n<type>file</type>\n<content>\n",
            binding.path
        ))?;
        let count = result.details["totalLines"].as_u64()?;
        if result.details["endLine"] != count {
            return None;
        }
        let numbered = body.strip_suffix(&format!(
            "\n\n(End of file - total {count} lines)\n</content>"
        ))?;
        if numbered.lines().count() as u64 != count {
            return None;
        }
        let mut source = String::new();
        for (i, line) in numbered.lines().enumerate() {
            let original = line.strip_prefix(&format!("{}: ", i + 1))?;
            if original.contains("... (line truncated to ") {
                return None;
            }
            source.push_str(original);
            source.push('\n');
        }
        let value = if source.len() <= 4096 && !source.contains('.') {
            inline_integer_call(&format!("Compute {call} where {}", source.trim()))
        } else {
            None
        };
        Some(ReadEvidence {
            digest: crate::achl::sha256_hex(text.as_bytes()),
            value,
        })
    }

    pub fn check(&self, content: &[Block], read_value: Option<i128>) -> Result<(), ResponseError> {
        use ResponseError::{Format, Mismatch};
        let text: String = content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if matches!(
            self.contract,
            Contract::JsonObject | Contract::IntegerAnswer
        ) {
            crate::achl::reject_duplicate_json_keys(text.as_bytes())
                .map_err(|_| Format("invalid_json"))?;
            if self.contract == Contract::IntegerAnswer {
                #[derive(serde::Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Answer {
                    answer: i128,
                }
                if !text.trim_start().starts_with('{') {
                    return Err(Format("expected answer object"));
                }
                let obj: Answer = serde_json::from_str(&text)
                    .map_err(|_| Format("expected only an integer answer field"))?;
                if read_value.is_some_and(|expected| obj.answer != expected) {
                    return Err(Mismatch);
                }
            } else {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text)
                    .map_err(|_| Format("invalid_json"))?;
            }
        } else if self.contract == Contract::Integer {
            let n = text.trim();
            let digits = n.strip_prefix(['-', '+']).unwrap_or(n);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Format("expected a single integer without explanation"));
            }
            if let Some(expected) = self.verified_integer
                && n.parse::<i128>() != Ok(expected)
            {
                return Err(Mismatch);
            }
        } else if text.trim().is_empty() {
            return Err(Format("empty_answer"));
        }
        Ok(())
    }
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
