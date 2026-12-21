//! Stage only the selected package and explicit inputs. No host bind mounts.
use super::{dependencies, resolver, resources, security};
use crate::{agent::skills::Skill, tools::path::WorkspaceRoot};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
pub(super) const LIMIT: u64 = 8 * 1024 * 1024;
pub(super) fn worker(
    action: &str,
    data: &[u8],
    cap: usize,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let image = std::env::var("RLA_SKILL_IMAGE")
        .map_err(|_| "Missing RLA_SKILL_IMAGE (trusted local Docker image ID)")?;
    crate::execution::sandbox::run(
        &image,
        include_str!("worker.py"),
        &[action],
        data,
        cap,
        cancel,
    )
}
pub(super) fn run(
    skill: &Skill,
    ws: &WorkspaceRoot,
    args: &Value,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let script_raw = args["script"].as_str().ok_or("Missing script path")?;
    let script = super::compatibility::resource(skill, script_raw)?;
    if !script.starts_with("scripts/")
        || !matches!(script.rsplit('.').next(), Some("py" | "js" | "mjs" | "cjs"))
    {
        return Err("Expected a packaged Python or Node script".into());
    }
    let requirements = dependencies::requirements(skill)?;
    let preflight = dependencies::preflight(&requirements);
    if preflight["ready"] != true {
        let missing: Vec<&str> = preflight["missing"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        return Err(format!(
            "Missing or unsupported runtime/dependencies (auto-install disabled): {}",
            missing.join(", ")
        ));
    }
    let _authorized_script =
        resolver::authorize_resource(&skill.base_dir, std::path::Path::new(&script), true)?;
    let mut files = serde_json::Map::new();
    let mut remaining = 16 * 1024 * 1024u64;
    let mut add = |name: String, data: Vec<u8>| -> Result<(), String> {
        remaining = remaining
            .checked_sub(data.len() as u64)
            .ok_or("Skill bundle exceeds 16 MiB")?;
        if files
            .insert(name, Value::String(STANDARD.encode(data)))
            .is_some()
        {
            return Err("Duplicate staged path".into());
        }
        Ok(())
    };
    for path in resources::list(skill)? {
        if cancel.is_cancelled() {
            return Err("Cancelled".into());
        }
        if !matches!(
            path.split('/').next(),
            Some("scripts" | "assets" | "templates" | "references" | "ooxml")
        ) {
            continue;
        }
        let bytes = resolver::resolve(skill, &path, resolver::ROOTS, LIMIT)?;
        add(path, bytes)?;
    }
    for input in args["inputs"].as_array().into_iter().flatten() {
        let raw_input = input.as_str().ok_or("Invalid input filename")?;
        let name = security::relative(raw_input)?;
        if name.contains('/')
            || matches!(name.as_str(), "package.json" | "node_modules" | "SKILL.md")
        {
            return Err("Invalid input filename".into());
        }
        let bytes = security::read(ws.root(), &name, LIMIT)?;
        add(name, bytes)?;
    }
    if !files.contains_key(&script) {
        return Err("Script unavailable".into());
    }
    let request = json!({"script":script,"files":files,"args":args["args"],"output":args["path"],"requirements":requirements});
    worker(
        "run",
        &serde_json::to_vec(&request).unwrap(),
        LIMIT as usize,
        cancel,
    )
}
