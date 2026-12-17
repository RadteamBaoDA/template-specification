//! YAML frontmatter parser and UTF-8 BOM helpers (MIT, see third_party/earendil/LICENSE).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::agent::text::normalize_to_lf;

pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

pub fn split_bom(text: &str) -> (&str, &str) {
    if let Some(rest) = text.strip_prefix('\u{feff}') {
        ("\u{feff}", rest)
    } else {
        ("", text)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedFrontmatter {
    pub fields: BTreeMap<String, Value>,
    pub body: String,
}

pub fn parse_frontmatter(content: &str) -> Result<ParsedFrontmatter, String> {
    let normalized = normalize_to_lf(strip_bom(content));
    if !normalized.starts_with("---\n") && normalized.as_ref() != "---" {
        return Ok(ParsedFrontmatter {
            fields: BTreeMap::new(),
            body: normalized.into_owned(),
        });
    }
    let Some(end_offset) = normalized[3..].find("\n---") else {
        return Ok(ParsedFrontmatter {
            fields: BTreeMap::new(),
            body: normalized.into_owned(),
        });
    };
    let end_index = 3 + end_offset;
    let after_marker = &normalized[end_index + 4..];
    if !after_marker.is_empty() && !after_marker.starts_with('\n') {
        return Ok(ParsedFrontmatter {
            fields: BTreeMap::new(),
            body: normalized.into_owned(),
        });
    }
    let yaml_str = &normalized[4..end_index];
    let body = after_marker.trim().to_owned();
    let fields = parse_simple_yaml_map(yaml_str)?;
    Ok(ParsedFrontmatter { fields, body })
}

pub fn strip_frontmatter(content: &str) -> String {
    parse_frontmatter(content)
        .map(|parsed| parsed.body)
        .unwrap_or_else(|_| normalize_to_lf(strip_bom(content)).into_owned())
}

fn parse_simple_yaml_map(yaml: &str) -> Result<BTreeMap<String, Value>, String> {
    let mut map = BTreeMap::new();
    let lines: Vec<&str> = yaml.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let raw_line = lines[i];
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        if raw_line.starts_with(' ') || raw_line.starts_with('\t') {
            i += 1;
            continue;
        }
        let Some((raw_key, raw_val)) = raw_line.split_once(':') else {
            return Err(format!("invalid frontmatter line: {trimmed}"));
        };
        let key = raw_key.trim();
        if key.is_empty() {
            return Err("empty frontmatter key".into());
        }
        let val_trimmed = raw_val.trim();
        if matches!(val_trimmed, "|" | ">" | "|-" | ">-") {
            let fold = val_trimmed.starts_with('>');
            let mut block_lines = Vec::new();
            i += 1;
            while i < lines.len()
                && (lines[i].starts_with(' ')
                    || lines[i].starts_with('\t')
                    || lines[i].trim().is_empty())
            {
                block_lines.push(lines[i].trim_start());
                i += 1;
            }
            let joined = if fold {
                block_lines.join(" ").trim().to_owned()
            } else {
                block_lines.join("\n").trim_end().to_owned()
            };
            map.insert(key.to_owned(), Value::String(joined));
            continue;
        }
        if val_trimmed.is_empty() {
            let mut items = Vec::new();
            let mut nested = serde_json::Map::new();
            let mut j = i + 1;
            while j < lines.len() {
                let raw_next = lines[j];
                let next = raw_next.trim();
                if next.is_empty() || next.starts_with('#') {
                    j += 1;
                    continue;
                }
                // Unindented `- ` items are accepted under an empty-value key.
                if !raw_next.starts_with(' ')
                    && !raw_next.starts_with('\t')
                    && !next.starts_with("- ")
                {
                    break;
                }
                if let Some(item) = next.strip_prefix("- ") {
                    items.push(parse_yaml_scalar(item.trim()));
                    j += 1;
                } else if let Some((nk, nv)) = next.split_once(':') {
                    let nk = nk.trim();
                    if !nk.is_empty() {
                        nested.insert(nk.to_owned(), parse_yaml_scalar(nv.trim()));
                    }
                    j += 1;
                } else {
                    break;
                }
            }
            if !items.is_empty() {
                map.insert(key.to_owned(), Value::Array(items));
                i = j;
                continue;
            }
            if !nested.is_empty() {
                map.insert(key.to_owned(), Value::Object(nested));
                i = j;
                continue;
            }
        }
        // Plain scalar continuation: more-indented lines that are not `key: value`
        // pairs or list items are folded into the value with single spaces.
        // ponytail: no quoted/flow multi-line values; add when a skill needs them.
        let mut value = val_trimmed.to_owned();
        let mut j = i + 1;
        if !val_trimmed.is_empty() && !val_trimmed.starts_with(['"', '\'']) {
            while j < lines.len() {
                let raw_next = lines[j];
                let next = raw_next.trim();
                let indented = raw_next.starts_with(' ') || raw_next.starts_with('\t');
                if !indented
                    || next.is_empty()
                    || next.starts_with('#')
                    || next.starts_with("- ")
                    || looks_like_key_line(next)
                {
                    break;
                }
                value.push(' ');
                value.push_str(next);
                j += 1;
            }
        }
        map.insert(key.to_owned(), parse_yaml_scalar(&value));
        i = j;
    }
    Ok(map)
}

/// True for `key:` / `key: value` (a URL or `e.g.: x` inside prose is not a key line).
fn looks_like_key_line(line: &str) -> bool {
    line.split_once(':').is_some_and(|(k, rest)| {
        !k.is_empty()
            && k.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && (rest.is_empty() || rest.starts_with(' '))
    })
}

/// Splits the inside of a flow sequence on top-level commas, honouring quotes.
fn split_flow_items(inner: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut quote: Option<char> = None;
    let mut start = 0;
    for (idx, ch) in inner.char_indices() {
        match quote {
            Some(q) if ch == q => quote = None,
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == ',' => {
                items.push(&inner[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    items.push(&inner[start..]);
    items
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_yaml_scalar(raw: &str) -> Value {
    if raw.is_empty() {
        return Value::String(String::new());
    }
    if (raw.starts_with('"') && raw.ends_with('"') && raw.len() >= 2)
        || (raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2)
    {
        let inner = &raw[1..raw.len() - 1];
        if raw.starts_with('"') {
            let unescaped = inner
                .replace("\\\"", "\"")
                .replace("\\n", "\n")
                .replace("\\t", "\t")
                .replace("\\\\", "\\");
            return Value::String(unescaped);
        }
        return Value::String(inner.replace("''", "'"));
    }
    let clean = strip_inline_comment(raw).trim();
    // Prose such as `[beta] x [y]` stays a string: a flow list has no inner brackets.
    if let Some(inner) = clean
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .filter(|s| !s.contains(['[', ']']))
    {
        return Value::Array(
            split_flow_items(inner)
                .into_iter()
                .map(parse_yaml_scalar)
                .collect(),
        );
    }
    match clean {
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        "null" | "~" => Value::Null,
        other => {
            if let Ok(n) = other.parse::<i64>() {
                Value::Number(n.into())
            } else if let Ok(f) = other.parse::<f64>()
                && let Some(num) = serde_json::Number::from_f64(f)
            {
                Value::Number(num)
            } else {
                Value::String(other.to_owned())
            }
        }
    }
}

fn strip_inline_comment(raw: &str) -> &str {
    for (idx, _) in raw.match_indices('#') {
        if idx == 0 || raw.as_bytes()[idx - 1].is_ascii_whitespace() {
            return &raw[..idx];
        }
    }
    raw
}
