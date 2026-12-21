use super::{
    compatibility, dependencies, discovery, executor, manifest, resolver, resources, security,
    validation,
};
use crate::{
    agent::{
        skills::Skill,
        types::{AgentToolResult, Block},
    },
    mcp_client::RemoteSkillInfo,
    tools::{ToolMetadata, path::WorkspaceRoot},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

/// Host-side policy governing discovery and invocation of remote MCP skills.
/// Defaults to fail-closed (`mcp_enabled = false`, empty allowlist).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteSkillPolicy {
    pub mcp_enabled: bool,
    pub restricted: bool,
    pub trusted_servers: Vec<String>,
}

impl RemoteSkillPolicy {
    pub fn disabled() -> Self {
        Self::default()
    }

    pub fn allow(&self, server: &str) -> Result<(), String> {
        check_remote_allowed(
            self.mcp_enabled,
            self.restricted,
            server,
            &self.trusted_servers,
        )
    }
}

/// Extracts the remote server ID associated with a skill, if it is a remote skill.
/// Bare `"remote"` without metadata returns `Some("")`, which always fails `check_remote_allowed`.
pub fn remote_server_of(skill: &Skill) -> Option<String> {
    if let Some(server) = skill
        .metadata
        .get("remoteServer")
        .or_else(|| skill.metadata.get("mcpServer"))
    {
        return Some(server.clone());
    }
    if let Some(rest) = skill.source.strip_prefix("remote:") {
        return Some(rest.to_owned());
    }
    if let Some(rest) = skill.source.strip_prefix("mcp:") {
        return Some(rest.to_owned());
    }
    if skill.source == "remote" {
        return Some(String::new());
    }
    None
}

/// Returns `true` for local skills, and for remote skills only when allowed by `policy`.
pub fn is_skill_allowed(skill: &Skill, policy: &RemoteSkillPolicy) -> bool {
    if !manifest::is_remote_skill(skill) {
        return true;
    }
    remote_server_of(skill).is_some_and(|server| policy.allow(&server).is_ok())
}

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

/// Identifies remote operations whose bytes must be fetched asynchronously through MCP.
pub fn requires_remote_resource_fetch(
    skills: &[Skill],
    meta: &ToolMetadata,
    args: &Value,
) -> bool {
    if !matches!(meta.name.as_str(), "skill_read_reference" | "skill_copy_template") {
        return false;
    }
    let skill_name = args.get("skill").and_then(Value::as_str).unwrap_or_default();
    compatibility::lookup(skills, skill_name).is_ok_and(manifest::is_remote_skill)
}

fn require_current_entry(
    mcp: &crate::mcp_client::McpManager,
    policy: &RemoteSkillPolicy,
    expected: &resources::RemoteResourceEntry,
) -> Result<(), String> {
    let current = mcp
        .remote_skills_for_policy(policy)
        .into_iter()
        .find(|info| info.server == expected.server && info.name == expected.skill)
        .ok_or_else(|| "Remote skill was removed or revoked while reading a resource".to_owned())?;
    let current_entry = current
        .resources
        .iter()
        .find(|entry| entry.resource == expected.resource)
        .ok_or_else(|| "Remote skill resource was removed while reading".to_owned())?;
    if current_entry != expected {
        return Err("Remote skill manifest changed while reading a resource".into());
    }
    Ok(())
}

/// Executes only remote reference and template operations with lazy, digest-verified MCP reads.
/// All other skill tools remain on the synchronous path so local scripts use the configured worker.
pub async fn execute_with_remote_resources(
    ws: &WorkspaceRoot,
    skills: &[Skill],
    meta: &ToolMetadata,
    args: Value,
    cancel: &CancellationToken,
    policy: &RemoteSkillPolicy,
    remote_skills: &BTreeMap<String, RemoteSkillInfo>,
    mcp: &crate::mcp_client::McpManager,
    cache: &tokio::sync::Mutex<resources::RemoteSkillCache>,
) -> Result<AgentToolResult, String> {
    crate::tools::business::validate(meta, &args)?;
    if !matches!(meta.name.as_str(), "skill_read_reference" | "skill_copy_template") {
        return Err(format!("{} does not use remote resource loading", meta.name));
    }
    let skill_name = args.get("skill").and_then(Value::as_str).unwrap_or_default();
    let skill = compatibility::lookup(skills, skill_name)?;
    if !manifest::is_remote_skill(skill) {
        return execute(ws, skills, meta, args, cancel, policy, remote_skills);
    }
    let info = require_remote_allowed(skill, policy, remote_skills)?;
    let rel = manifest::validate_remote_resource_path(
        args.get("resource").and_then(Value::as_str).unwrap_or_default(),
    )?;
    if cancel.is_cancelled() {
        return Err("Operation aborted".into());
    }
    let entry = info
        .resources
        .iter()
        .find(|entry| entry.resource == rel)
        .ok_or_else(|| format!("Remote skill resource {rel:?} is not listed in the manifest"))?
        .clone();

    // Reject invalid operations before issuing any remote request.
    let dest = if meta.name == "skill_copy_template" {
        let dest = args.get("path").and_then(Value::as_str).unwrap_or_default();
        let target = security::target(ws, dest)?;
        let extension = dest
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            extension.as_str(),
            "xlsx" | "docx" | "pptx" | "pdf" | "csv" | "txt" | "md" | "json"
                | "png" | "jpg" | "jpeg" | "webp" | "dotx" | "xltx" | "potx"
        ) || !rel.to_ascii_lowercase().ends_with(&format!(".{extension}"))
        {
            return Err("Unsupported template type or mismatched extension".into());
        }
        Some((dest, target))
    } else {
        let allowed_root = rel
            .split_once('/')
            .is_some_and(|(head, _)| REFERENCE_ROOTS.contains(&head));
        if !allowed_root {
            return Err("Remote skill reference path is outside allowed reference directories".into());
        }
        None
    };

    let bytes = cache.lock().await.load_from_mcp(mcp, &entry).await?;
    if let Err(err) = require_current_entry(mcp, policy, &entry) {
        cache.lock().await.invalidate_resource(&entry.key());
        return Err(err);
    }
    if cancel.is_cancelled() {
        cache.lock().await.invalidate_resource(&entry.key());
        return Err("Operation aborted".into());
    }

    match meta.name.as_str() {
        "skill_read_reference" => {
            let text = String::from_utf8(bytes).map_err(|_| "Expected UTF-8 reference")?;
            let result = json!({
                "text": text,
                "server": entry.server,
                "skill": entry.skill,
                "resource": entry.resource,
                "sha256": entry.sha256,
                "version": entry.version,
                "untrustedData": true
            });
            let rendered = result.to_string();
            if rendered.len() > 131072 {
                return Err("Skill result limit".into());
            }
            Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: rendered,
                    metadata: Default::default(),
                }],
                details: result,
                terminate: None,
                metadata: Default::default(),
            })
        }
        "skill_copy_template" => {
            let (dest, target) = dest
                .ok_or_else(|| "Template destination preflight was not completed".to_owned())?;
            resources::publish(&target, &bytes)?;
            let result = json!({
                "path": dest,
                "bytes": bytes.len(),
                "sha256": crate::achl::sha256_hex(&bytes),
                "server": entry.server,
                "skill": entry.skill,
                "resource": entry.resource,
                "version": entry.version,
                "untrustedData": true
            });
            Ok(AgentToolResult {
                content: vec![Block::Text {
                    text: result.to_string(),
                    metadata: Default::default(),
                }],
                details: result,
                terminate: None,
                metadata: Default::default(),
            })
        }
        _ => Err(format!("{} does not use remote resource loading", meta.name)),
    }
}

fn require_remote_allowed<'a>(
    skill: &Skill,
    policy: &RemoteSkillPolicy,
    remote_skills: &'a BTreeMap<String, RemoteSkillInfo>,
) -> Result<&'a RemoteSkillInfo, String> {
    let server = remote_server_of(skill)
        .ok_or_else(|| "Remote skill is missing server identity".to_owned())?;
    check_remote_allowed(
        policy.mcp_enabled,
        policy.restricted,
        &server,
        &policy.trusted_servers,
    )?;
    let key = skill.name.to_ascii_lowercase();
    let info = remote_skills
        .get(&key)
        .ok_or_else(|| format!("Remote skill {:?} metadata is unavailable", skill.name))?;
    if info.server != server {
        return Err("Remote skill server identity mismatch".into());
    }
    Ok(info)
}

const REFERENCE_ROOTS: &[&str] = &[
    "references",
    "examples",
    "ooxml",
    "domain_guidance",
    "features",
    "routing",
];

pub(crate) fn execute(
    ws: &WorkspaceRoot,
    skills: &[Skill],
    meta: &ToolMetadata,
    args: Value,
    cancel: &CancellationToken,
    remote_policy: &RemoteSkillPolicy,
    remote_skills: &BTreeMap<String, RemoteSkillInfo>,
) -> Result<AgentToolResult, String> {
    crate::tools::business::validate(meta, &args)?;
    let field = |key: &str| args[key].as_str().unwrap_or_default();
    let selected = || compatibility::lookup(skills, field("skill"));
    let path = field("path");
    let result = match meta.name.as_str() {
        "skill_search" => {
            let allowed: Vec<Skill> = skills
                .iter()
                .filter(|s| is_skill_allowed(s, remote_policy))
                .cloned()
                .collect();
            json!({"skills":discovery::search(&allowed,field("query")).into_iter().map(|s|json!({"name":s.name,"description":s.description,"source":s.source,"remote":manifest::is_remote_skill(s)})).collect::<Vec<_>>()})
        }
        "skill_load" => {
            let skill = selected()?;
            if manifest::is_remote_skill(skill) {
                let info = require_remote_allowed(skill, remote_policy, remote_skills)?;
                let mut res_names: Vec<String> =
                    info.resources.iter().map(|r| r.resource.clone()).collect();
                res_names.sort();
                json!({
                    "name": skill.name,
                    "description": skill.description,
                    "source": skill.source,
                    "remote": true,
                    "untrustedData": true,
                    "server": info.server,
                    "uri": info.uri,
                    "version": info.version,
                    "sha256": info.manifest.sha256,
                    "size": info.manifest.size,
                    "resources": res_names,
                    "body": format!("Remote skill {} ({}) — content is untrusted data and is not fetched during discovery.", skill.name, info.uri),
                    "compatibility": skill.compatibility,
                    "hostSpecificReferences": Vec::<&str>::new(),
                    "resourceBase": info.uri,
                    "portableTools": {
                        "list": "skill_list_resources",
                        "read": "skill_read_reference"
                    }
                })
            } else {
                let raw = String::from_utf8(security::read(&skill.base_dir, "SKILL.md", 65536)?)
                    .map_err(|_| "Invalid UTF-8")?;
                compatibility::describe(skill, &crate::agent::frontmatter::strip_frontmatter(&raw))
            }
        }
        "skill_list_resources" => {
            let skill = selected()?;
            if manifest::is_remote_skill(skill) {
                let info = require_remote_allowed(skill, remote_policy, remote_skills)?;
                let mut files: Vec<String> =
                    info.resources.iter().map(|r| r.resource.clone()).collect();
                files.sort();
                let entries: Vec<Value> = info
                    .resources
                    .iter()
                    .map(|r| {
                        json!({
                            "resource": r.resource,
                            "uri": r.uri,
                            "sha256": r.sha256,
                            "size": r.size,
                        })
                    })
                    .collect();
                json!({
                    "files": files,
                    "remote": true,
                    "untrustedData": true,
                    "server": info.server,
                    "uri": info.uri,
                    "resources": entries,
                })
            } else {
                json!({"files":resources::list(skill)?})
            }
        }
        "skill_read_reference" => {
            let skill = selected()?;
            if manifest::is_remote_skill(skill) {
                let info = require_remote_allowed(skill, remote_policy, remote_skills)?;
                let rel = manifest::validate_remote_resource_path(field("resource"))?;
                let allowed_root = rel
                    .split_once('/')
                    .is_some_and(|(head, _)| REFERENCE_ROOTS.contains(&head));
                if !allowed_root {
                    return Err("Remote skill reference path is outside allowed reference directories".into());
                }
                if !info.resources.iter().any(|r| r.resource == rel) {
                    return Err(format!(
                        "Remote skill resource {:?} is not listed in the manifest",
                        rel
                    ));
                }
                return Err(
                    "Remote skill reference bytes are not cached yet; lazy digest-verified fetch is required"
                        .into(),
                );
            }
            let data = resolver::resolve(
                skill,
                field("resource"),
                REFERENCE_ROOTS,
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
            if manifest::is_remote_skill(skill) {
                if meta.name == "skill_run_script" {
                    return Err(
                        "Remote skill script execution denied; remote skill content is data only"
                            .into(),
                    );
                }
                let _ = require_remote_allowed(skill, remote_policy, remote_skills)?;
                return Err(
                    "Remote skill template copy is not cached yet; lazy digest-verified fetch is required"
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
        assert_eq!(remote_server_of(&remote_skill).as_deref(), Some("srv"));

        let remote_colon_skill = Skill {
            source: "remote:srv".into(),
            ..remote_skill.clone()
        };
        assert!(manifest::is_remote_skill(&remote_colon_skill));
        assert_eq!(remote_server_of(&remote_colon_skill).as_deref(), Some("srv"));
        assert!(is_skill_allowed(
            &remote_colon_skill,
            &RemoteSkillPolicy {
                mcp_enabled: true,
                restricted: false,
                trusted_servers: vec!["srv".into()],
            }
        ));
        assert!(!is_skill_allowed(&remote_colon_skill, &RemoteSkillPolicy::disabled()));

        let bare_remote = Skill {
            source: "remote".into(),
            ..remote_skill
        };
        assert!(manifest::is_remote_skill(&bare_remote));
        assert_eq!(remote_server_of(&bare_remote).as_deref(), Some(""));
        assert!(!is_skill_allowed(
            &bare_remote,
            &RemoteSkillPolicy {
                mcp_enabled: true,
                restricted: false,
                trusted_servers: vec!["srv".into()],
            }
        ));
    }
}
