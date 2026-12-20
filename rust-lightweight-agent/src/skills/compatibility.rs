//! Accept provider casing only when unambiguous. Aliases do not confer permissions.
use crate::agent::skills::Skill;
use serde_json::{Value, json};
pub(super) fn lookup<'a>(skills: &'a [Skill], name: &str) -> Result<&'a Skill, String> {
    if let Some(s) = skills.iter().find(|s| s.name == name) {
        return Ok(s);
    }
    let mut matches = skills.iter().filter(|s| s.name.eq_ignore_ascii_case(name));
    let s = matches.next().ok_or("Unknown or unavailable skill")?;
    if matches.next().is_some() {
        return Err("Ambiguous skill alias".into());
    }
    Ok(s)
}
pub(super) fn describe(s: &Skill, body: &str) -> Value {
    let host_only = [
        "artifact_session.js",
        "load_workspace_dependencies",
        "@oai/artifact-tool",
        "/mnt/skills/",
        "/mnt/data/",
        "/home/claude/",
    ]
    .into_iter()
    .filter(|p| body.contains(p))
    .collect::<Vec<_>>();
    json!({"name":s.name,"body":body,"compatibility":s.compatibility,"hostSpecificReferences":host_only,"resourceBase":"skill root","portableTools":{"read":"skill_read_reference","copy":"skill_copy_template","scripts":"skill_run_script","check":"skill_validate_output"}})
}

pub(super) fn resource(skill: &Skill, raw: &str) -> Result<String, String> {
    let mut path = raw;
    for marker in ["./", "$SKILL_DIR/", "${SKILL_DIR}/", "${CLAUDE_SKILL_DIR}/"] {
        if let Some(rest) = path.strip_prefix(marker) {
            path = rest;
            break;
        }
    }
    if let Some(rest) = path.strip_prefix("/mnt/skills/public/") {
        let (name, file) = rest.split_once('/').ok_or("Missing packaged resource")?;
        if !skill.name.eq_ignore_ascii_case(name) {
            return Err("Reference names another skill".into());
        }
        path = file;
    }
    super::security::relative(path)
}
