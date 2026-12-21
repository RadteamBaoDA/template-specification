use super::security;
use crate::agent::skills::Skill;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::ErrorKind;

const UNSUPPORTED_RUNTIMES: &[&str] = &[
    "vendor-runtime",
    "oai-runtime",
    "openai-runtime",
    "anthropic-runtime",
    "claude-runtime",
    "artifact-tool",
    "@oai/artifact-tool",
];

fn normalize_runtime_token(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c: char| matches!(c, ',' | ';' | '.' | ':' | '(' | ')' | '[' | ']' | '"' | '\''))
        .to_ascii_lowercase()
}

fn is_unsupported_runtime(raw: &str) -> Option<String> {
    let token = normalize_runtime_token(raw);
    if token.is_empty() {
        return None;
    }
    if UNSUPPORTED_RUNTIMES.contains(&token.as_str()) || token.ends_with("-runtime") {
        Some(token)
    } else {
        None
    }
}

fn collect_unsupported_from_text(text: &str, out: &mut BTreeSet<String>) {
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '|')) {
        if let Some(name) = is_unsupported_runtime(token) {
            out.insert(name);
        }
    }
}

fn collect_unsupported_from_requirements_txt(text: &str, out: &mut BTreeSet<String>) {
    for line in text.lines() {
        let stripped = line.split('#').next().unwrap_or_default().trim();
        if stripped.is_empty() {
            continue;
        }
        let pkg = stripped
            .split(|c: char| c.is_whitespace() || matches!(c, '=' | '<' | '>' | '!' | '~' | ';' | '['))
            .next()
            .unwrap_or_default();
        if let Some(name) = is_unsupported_runtime(pkg) {
            out.insert(name);
        }
    }
}

fn collect_unsupported_from_package_json(npm: &Value, out: &mut BTreeSet<String>) {
    for section in [
        "dependencies",
        "optionalDependencies",
        "peerDependencies",
        "engines",
    ] {
        if let Some(obj) = npm.get(section).and_then(Value::as_object) {
            for key in obj.keys() {
                if let Some(name) = is_unsupported_runtime(key) {
                    out.insert(name);
                }
            }
        }
    }
}

pub(super) fn requirements(skill: &Skill) -> Result<Value, String> {
    let manifest = |name: &str| -> Result<String, String> {
        match std::fs::symlink_metadata(skill.base_dir.join(name)) {
            Ok(_) => String::from_utf8(security::read(&skill.base_dir, name, 65536)?)
                .map_err(|_| "Invalid manifest text".into()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(_) => Err("Cannot inspect manifest".into()),
        }
    };
    let python = manifest("requirements.txt")?;
    let package = manifest("package.json")?;
    let npm: Value = if package.is_empty() {
        json!({})
    } else {
        serde_json::from_str(&package).map_err(|_| "Invalid package.json")?
    };
    let mut unsupported = BTreeSet::new();
    if let Some(compat) = skill.compatibility.as_deref() {
        collect_unsupported_from_text(compat, &mut unsupported);
    }
    for key in ["runtime", "runtimes", "requires", "engine", "engines"] {
        if let Some(val) = skill.metadata.get(key) {
            collect_unsupported_from_text(val, &mut unsupported);
        }
    }
    collect_unsupported_from_requirements_txt(&python, &mut unsupported);
    collect_unsupported_from_package_json(&npm, &mut unsupported);
    Ok(json!({
        "python": python,
        "node": npm.get("dependencies").cloned().unwrap_or(json!({})),
        "unsupportedRuntimes": unsupported.into_iter().collect::<Vec<_>>(),
    }))
}

pub(super) fn preflight(req: &Value) -> Value {
    let mut missing = Vec::<String>::new();
    if let Some(items) = req.get("unsupportedRuntimes").and_then(Value::as_array) {
        for item in items.iter().filter_map(Value::as_str) {
            if !missing.iter().any(|m| m == item) {
                missing.push(item.to_owned());
            }
        }
    }
    json!({
        "missing": missing,
        "ready": missing.is_empty(),
        "autoInstall": false,
    })
}

pub(super) fn probe(
    req: Value,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Value, String> {
    let local = preflight(&req);
    let local_missing: Vec<String> = local["missing"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToOwned::to_owned)
        .collect();
    match super::executor::worker("probe", &serde_json::to_vec(&req).unwrap(), 65536, cancel) {
        Ok(result) => {
            let mut report: Value =
                serde_json::from_slice(&result).map_err(|_| "Invalid dependency report")?;
            if !local_missing.is_empty() {
                let mut merged: Vec<String> = report["missing"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                for item in local_missing {
                    if !merged.iter().any(|m| m == &item) {
                        merged.push(item);
                    }
                }
                report["ready"] = Value::Bool(merged.is_empty());
                report["missing"] = json!(merged);
            }
            report["autoInstall"] = Value::Bool(false);
            Ok(report)
        }
        Err(_) if !local_missing.is_empty() => Ok(local),
        Err(err) => Err(err),
    }
}
