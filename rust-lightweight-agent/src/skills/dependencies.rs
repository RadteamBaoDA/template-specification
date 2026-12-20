use super::security;
use crate::agent::skills::Skill;
use serde_json::{Value, json};
pub(super) fn requirements(skill: &Skill) -> Result<Value, String> {
    let manifest = |name: &str| -> Result<String, String> {
        if !skill
            .base_dir
            .join(name)
            .try_exists()
            .map_err(|_| "Cannot inspect manifest")?
        {
            return Ok(String::new());
        }
        String::from_utf8(security::read(&skill.base_dir, name, 65536)?)
            .map_err(|_| "Invalid manifest text".into())
    };
    let package = manifest("package.json")?;
    let npm: Value = if package.is_empty() {
        json!({})
    } else {
        serde_json::from_str(&package).map_err(|_| "Invalid package.json")?
    };
    Ok(
        json!({"python":manifest("requirements.txt")?,"node":npm.get("dependencies").cloned().unwrap_or(json!({}))}),
    )
}
pub(super) fn probe(
    req: Value,
    cancel: &tokio_util::sync::CancellationToken,
) -> Result<Value, String> {
    let result =
        super::executor::worker("probe", &serde_json::to_vec(&req).unwrap(), 65536, cancel)?;
    serde_json::from_slice(&result).map_err(|_| "Invalid dependency report".into())
}
