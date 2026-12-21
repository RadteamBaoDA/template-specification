use super::{
    compatibility, dependencies, discovery, executor, manifest, resolver, resources, security,
    validation,
};
use crate::{
    agent::{
        skills::Skill,
        types::{AgentToolResult, Block},
    },
    tools::{ToolMetadata, path::WorkspaceRoot},
};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

/// Remote skill content is strictly data; executing scripts from remote skills is always denied.
pub fn deny_remote_script_execution(
    server: &str,
    skill: &str,
    script: &str,
) -> Result<Vec<u8>, String> {
    Err(format!(
        "Remote skill script execution denied for {server}/{skill}:{script}; remote skill content is data only"
    ))
}

/// Checks whether remote skill access is allowed under the current MCP and trust policy.
pub fn check_remote_allowed(
    mcp_enabled: bool,
    restricted: bool,
    server: &str,
    trusted_servers: &[String],
) -> Result<(), String> {
    if !mcp_enabled {
        return Err("Remote skills are disabled when MCP is disabled".into());
    }
    if restricted {
        return Err("Remote skills are disabled in restricted mode".into());
    }
    if !trusted_servers.iter().any(|s| s == server) {
        return Err(format!("Remote skill server {server:?} is not trusted"));
    }
    Ok(())
}

pub(crate) fn execute(
    ws: &WorkspaceRoot,
    skills: &[Skill],
    meta: &ToolMetadata,
    args: Value,
    cancel: &CancellationToken,
) -> Result<AgentToolResult, String> {
    crate::tools::business::validate(meta, &args)?;
    let field = |key: &str| args[key].as_str().unwrap_or_default();
    let selected = || compatibility::lookup(skills, field("skill"));
    let path = field("path");
    let result = match meta.name.as_str() {
        "skill_search" => {
            json!({"skills":discovery::search(skills,field("query")).into_iter().map(|s|json!({"name":s.name,"description":s.description})).collect::<Vec<_>>()})
        }
        "skill_load" => {
            let skill = selected()?;
            let raw = String::from_utf8(security::read(&skill.base_dir, "SKILL.md", 65536)?)
                .map_err(|_| "Invalid UTF-8")?;
            compatibility::describe(skill, &crate::agent::frontmatter::strip_frontmatter(&raw))
        }
        "skill_list_resources" => json!({"files":resources::list(selected()?)?}),
        "skill_read_reference" => {
            let data = resolver::resolve(
                selected()?,
                field("resource"),
                &[
                    "references",
                    "examples",
                    "ooxml",
                    "domain_guidance",
                    "features",
                    "routing",
                ],
                65536,
            )?;
            json!({"text":String::from_utf8(data).map_err(|_|"Expected UTF-8 reference")?})
        }
        "skill_check_dependencies" => {
            let skill = selected()?;
            if manifest::is_remote_skill(skill) {
                return Err(
                    "Remote skill dependency probing is denied; remote skill content is data only"
                        .into(),
                );
            }
            dependencies::probe(dependencies::requirements(skill)?, cancel)?
        }
        "skill_copy_template" | "skill_run_script" => {
            let target = security::target(ws, path)?;
            let skill = selected()?;
            if meta.name == "skill_run_script" && manifest::is_remote_skill(skill) {
                return Err(
                    "Remote skill script execution denied; remote skill content is data only"
                        .into(),
                );
            }
            let data = if meta.name == "skill_copy_template" {
                let extension = path
                    .rsplit_once('.')
                    .map(|(_, ext)| ext.to_ascii_lowercase())
                    .unwrap_or_default();
                if !matches!(
                    extension.as_str(),
                    "xlsx"
                        | "docx"
                        | "pptx"
                        | "pdf"
                        | "csv"
                        | "txt"
                        | "md"
                        | "json"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "webp"
                        | "dotx"
                        | "xltx"
                        | "potx"
                ) || !field("resource")
                    .to_ascii_lowercase()
                    .ends_with(&format!(".{extension}"))
                {
                    return Err("Unsupported template type or mismatched extension".into());
                }
                resolver::resolve(
                    skill,
                    field("resource"),
                    &["templates", "assets"],
                    executor::LIMIT,
                )?
            } else {
                executor::run(skill, ws, &args, cancel)?
            };
            let mut report = if meta.name == "skill_run_script" {
                validation::validate(path, &data, cancel)?
            } else {
                json!({"bytes":data.len(),"sha256":crate::achl::sha256_hex(&data)})
            };
            if cancel.is_cancelled() {
                return Err("Operation aborted".into());
            }
            resources::publish(&target, &data)?;
            report["path"] = path.into();
            report
        }
        "skill_validate_output" => {
            let data = security::read(ws.root(), path, executor::LIMIT)?;
            let checked = validation::validate(path, &data, cancel)?;
            if let Some(page) = args["visionPage"].as_u64() {
                #[cfg(feature = "documents")]
                {
                    let mut rendered = crate::documents::renderer::render(
                        &data,
                        checked["format"].as_str().unwrap(),
                        page,
                        cancel,
                    )?;
                    rendered.details["validation"] = checked;
                    return Ok(rendered);
                }
                #[cfg(not(feature = "documents"))]
                {
                    let _ = page;
                    return Err("Vision requires the documents feature".into());
                }
            }
            checked
        }
        _ => return Err("Unknown skill tool".into()),
    };
    let text = result.to_string();
    if text.len() > 131072 {
        return Err("Skill result limit".into());
    }
    Ok(AgentToolResult {
        content: vec![Block::Text {
            text,
            metadata: Default::default(),
        }],
        details: result,
        terminate: None,
        metadata: Default::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    #[test]
    fn remote_skill_policy_and_script_denial() {
        assert!(deny_remote_script_execution("srv", "docs", "scripts/run.py").is_err());
        assert!(check_remote_allowed(false, false, "srv", &["srv".into()]).is_err());
        assert!(check_remote_allowed(true, true, "srv", &["srv".into()]).is_err());
        assert!(check_remote_allowed(true, false, "srv", &[]).is_err());
        assert!(check_remote_allowed(true, false, "other", &["srv".into()]).is_err());
        assert!(check_remote_allowed(true, false, "srv", &["srv".into()]).is_ok());

        let remote_skill = Skill {
            name: "srv/docs".into(),
            description: "remote".into(),
            file_path: PathBuf::from("SKILL.md"),
            base_dir: PathBuf::from("."),
            source: "mcp:srv".into(),
            disable_model_invocation: false,
            license: None,
            compatibility: None,
            metadata: BTreeMap::new(),
            allowed_tools: Vec::new(),
            model: None,
        };
        assert!(manifest::is_remote_skill(&remote_skill));
    }
}
