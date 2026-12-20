use super::{
    compatibility, dependencies, discovery, executor, resolver, resources, security, validation,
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
            dependencies::probe(dependencies::requirements(selected()?)?, cancel)?
        }
        "skill_copy_template" | "skill_run_script" => {
            let target = security::target(ws, path)?;
            let skill = selected()?;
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
