//! Branches can query only evidence already authorized for the parent.
//! Scratch files exist only in memory and in ephemeral worker tmpfs.
use super::Scope;
use crate::{adaptive::activity::AdaptiveActivity, agent::types::ToolCall};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
pub(crate) struct Snapshot<'a> {
    pub sources: &'a [String],
    pub calculator: bool,
    pub image: Option<&'a str>,
    pub scope: Scope,
}
impl<'a> Snapshot<'a> {
    pub fn new(
        activity: &'a AdaptiveActivity,
        calculator: bool,
        scope: Scope,
        image: Option<&'a str>,
    ) -> Self {
        Self {
            sources: &activity.review.sources,
            calculator,
            image,
            scope,
        }
    }
    pub fn declare(&self, tools: &mut Vec<Value>) {
        if self.scope == Scope::Answer {
            return;
        }
        if self.calculator {
            let m = crate::tools::business::metadata("calculator").unwrap();
            tools.push(
                json!({"name":"calculator","description":m.description,"parameters":m.parameters}),
            );
        }
        if self.sources.len() > 1 {
            tools.push(json!({"name":"evidence_read","description":"Read a private observation by 1-based index, optionally filter lines by literal substring.","parameters":{"type":"object","properties":{"id":{"type":"integer","minimum":1,"maximum":self.sources.len()-1},"search":{"type":"string"}},"required":["id"],"additionalProperties":false}}));
        }
        if self.scope == Scope::Isolated && self.image.is_some() {
            tools.push(json!({"name":"sandbox_python","description":"Run Python in private tmpfs. Previous scratch files persist in this candidate only. Print results to stdout.","parameters":{"type":"object","properties":{"code":{"type":"string","maxLength":8192}},"required":["code"],"additionalProperties":false}}))
        }
    }
    pub async fn execute(
        &self,
        call: &ToolCall,
        scratch: &mut Value,
        cancel: &CancellationToken,
    ) -> Option<String> {
        let args = Value::Object(call.arguments.clone());
        if args.to_string().len() > 16384 || cancel.is_cancelled() || self.scope == Scope::Answer {
            return None;
        }
        match call.name.as_str() {
            "calculator" if self.calculator => {
                let meta = crate::tools::business::metadata("calculator")?;
                crate::tools::business::validate(&meta, &args).ok()?;
                Some(crate::tools::business::calculate(&args).ok()?.to_string())
            }
            "evidence_read" => {
                let id = usize::try_from(args["id"].as_u64()?).ok()?;
                if id == 0 {
                    return None;
                }
                let s = self.sources.get(id)?;
                let search = args["search"].as_str().unwrap_or("");
                let text = s
                    .lines()
                    .filter(|line| line.contains(search))
                    .collect::<Vec<_>>()
                    .join("\n");
                let end = text.floor_char_boundary(8192);
                Some(json!({"text":&text[..end],"truncated":end<text.len()}).to_string())
            }
            "sandbox_python" if self.scope == Scope::Isolated => {
                let image = self.image?.to_owned();
                let code = args["code"].as_str()?;
                if code.len() > 8192 {
                    return None;
                }
                let data = serde_json::to_vec(&json!({"code":code,"files":scratch})).ok()?;
                let token = cancel.clone();
                let out = tokio::task::spawn_blocking(move || {
                    super::sandbox::run(
                        &image,
                        include_str!("branch.py"),
                        &[],
                        &data,
                        65536,
                        &token,
                    )
                })
                .await
                .ok()?
                .ok()?;
                let v: Value = serde_json::from_slice(&out).ok()?;
                let text = v["stdout"].as_str()?;
                if text.len() > 8192 || !v["files"].is_object() {
                    return None;
                }
                *scratch = v["files"].clone();
                Some(text.into())
            }
            _ => None,
        }
    }
}
