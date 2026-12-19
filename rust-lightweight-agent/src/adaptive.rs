//! Request-local adaptation. Selection changes guidance and visibility, never grants.
mod analysis;
pub use analysis::Analysis;
use analysis::Profile;
use crate::verification::Check;
use crate::agent::types::{AgentEvent, Block, Message, UserContent};
use crate::tools::ToolRegistry;
use serde::Deserialize;
use std::{collections::BTreeMap, io::Read, path::Path};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    trigger: String,
    language: String,
    #[serde(default)]
    model: Option<String>,
    text: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Workflow {
    signals: Vec<String>,
    workflow: String,
    tools: Vec<String>,
    #[serde(default)]
    required: Vec<String>,
    #[serde(default)]
    artifacts: Vec<String>,
    lessons: Vec<Lesson>,
    #[serde(default)]
    checks: Vec<Check>,
    #[serde(default)]
    repair: bool,
    #[serde(default)]
    steps:Vec<String>,

}

#[derive(Clone, Debug)]
pub struct Adaptive {
    mode: String,
    revision:String,
    digest:String,
    profiles:BTreeMap<String,Profile>,
    catalog: BTreeMap<String, Workflow>,
    pub require_json: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub family: String,
    pub analysis:Analysis,
    pub revision:String,
    pub steps:Vec<String>,
    pub profile:Profile,
    pub checks:Vec<Check>,
    pub repair:bool,
    sources:BTreeMap<String,String>,
    pub compact: bool,
    pub guidance: String,
    pub lesson: Option<String>,
    pub defer: Vec<String>,
    pub required: Vec<String>,
    artifacts: Vec<(String, Option<String>)>,
    pub require_json: bool,
}

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    schema:u8,
    revision:String,
    workflows:BTreeMap<String,Workflow>,
    #[serde(default)]
    profiles:BTreeMap<String,Profile>,
}

impl Adaptive {
    pub fn digest(&self)->&str{&self.digest}
    pub fn revision(&self)->&str{&self.revision}
    pub fn load(mode:&str,path:&Path,expected:Option<&str>,fallback:bool)->Result<Self,String>{
        // Only absence can select the built-in baseline. Malformed, unreadable or
        // mismatched releases are never silently replaced.
        let selected=if fallback && !path.try_exists().map_err(|e|e.to_string())? {
            Self::new(mode)?
        }else{ Self::from_file(mode,path)? };
        if expected.is_some_and(|v|!v.eq_ignore_ascii_case(selected.digest())){return Err("adaptive catalog digest mismatch".into())}
        Ok(selected)
    }
    pub fn new(mode: &str) -> Result<Self, String> {
        Self::parse(mode, include_str!("harnesses.json"))
    }
    pub fn from_file(mode: &str, path: &Path) -> Result<Self, String> {
        let mut raw = String::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(65537).read_to_string(&mut raw))
            .map_err(|e| format!("adaptive catalog: {e}"))?;
        Self::parse(mode, &raw)
    }
    fn parse(mode: &str, raw: &str) -> Result<Self, String> {
        if raw.len() > 65536 {
            return Err("adaptive catalog exceeds 64 KiB".into());
        }
        crate::achl::reject_duplicate_json_keys(raw.as_bytes()).map_err(|e| e.code().to_owned())?;
        let digest=crate::achl::sha256_hex(raw.as_bytes());
        let json:serde_json::Value=serde_json::from_str(raw).map_err(|e|e.to_string())?;
        let (catalog,revision,profiles)=if json.get("schema").is_some(){
            let release:Release=serde_json::from_value(json).map_err(|e|e.to_string())?;
            if release.schema!=1 || release.revision.is_empty() || release.revision.len()>64 || !release.revision.bytes().all(|c|c.is_ascii_alphanumeric() || b"._-".contains(&c)){return Err("invalid adaptive revision".into())}
            for profile in release.profiles.values(){
                if profile.max_visible.is_some_and(|n|!(1..=128).contains(&n)) || profile.ascii_chars_per_token.is_some_and(|n|!(1..=8).contains(&n)) || profile.non_ascii_tokens_per_char.is_some_and(|n|!(1..=6).contains(&n)) || profile.response_reserve==Some(0){return Err("invalid adaptive profile".into())}
            }
            (release.workflows,release.revision,release.profiles)
        }else{(serde_json::from_value(json).map_err(|e|e.to_string())?,format!("catalog-{}",&digest[..12]),BTreeMap::new())};
        if catalog.is_empty() || (mode != "auto" && !catalog.contains_key(mode)) {
            return Err("unknown adaptive family".into());
        }
        for (name, w) in &catalog {
            for check in &w.checks {check.validate(&w.artifacts)?;}
            if w.checks.len()>16 || w.steps.len()>12 || w.steps.iter().any(|s|s.trim().is_empty()||s.len()>160)
              || w.artifacts.iter().map(|n|n.to_lowercase()).collect::<std::collections::BTreeSet<_>>().len()!=w.artifacts.len()
              || (w.repair && (w.artifacts.is_empty() || !w.required.iter().any(|t|t=="write"))) {
                return Err("invalid adaptive checks, steps or repair policy".into())
            }
            if !matches!(
                name.as_str(),
                "professional" | "legal" | "office" | "web" | "code"
            ) || w.workflow.trim().is_empty()
                || w.workflow.len() > 4096
                || w.artifacts.len() > 8
                || w.signals.len() > 64
                || w.lessons.len() > 64
                || w.artifacts.iter().any(|s| {
                    s.contains(['/', '\\']) || crate::achl::validate_relative_path(s).is_err()
                })
                || w.signals.is_empty()
                || w.signals.iter().any(|s| normalize(s).is_empty())
                || w.lessons.iter().any(|l| {
                    normalize(&l.trigger).is_empty()
                        || l.text.trim().is_empty()
                        || l.text.len() > 1024
                        || !matches!(l.language.as_str(), "en" | "vi")
                })
            {
                return Err(format!("invalid adaptive workflow: {name}"));
            }
        }
        Ok(Self {
            mode: mode.into(),revision,digest,profiles,
            catalog,
            require_json: false,
        })
    }

    pub(crate) fn select(
        &self,
        input: &str,
        model: &str,
        window: u64,
        registry: &ToolRegistry,
    ) -> Result<Plan, String> {
        let query = format!(" {} ", normalize(input));
        let matches = |s: &str| query.contains(&format!(" {} ", normalize(s)));
        let mut family = self.mode.as_str();
        if family == "auto" {
            let mut best = 0;
            family = "general";
            for (name, w) in &self.catalog {
                let score = w.signals.iter().filter(|s| matches(s)).count();
                if score > best {
                    best = score;
                    family = name
                } else if score == best {
                    family = "general"
                }
            }
        }
        let compact = window <= 16384;
        let mut plan = Plan {
            family: family.into(),
            compact,
            guidance: "Clarify ambiguous requirements. State unresolved limitations.".into(),
            lesson: None,
            defer: vec![],
            required: vec![],
            artifacts: vec![],
            require_json: self.require_json,
        };
        if let Some(w) = self.catalog.get(family) {
            let visible = registry.selected_names();
            if w.required.iter().any(|t| !visible.contains(t)) {
                return Err("unsupported_capability: required adaptive tool unavailable".into());
            }
            let lang = if input.chars().any(|c| {
                matches!(
                    c,
                    'đ' | 'Đ' | 'ă' | 'Ă' | 'ư' | 'Ư' | 'ơ' | 'Ơ' | '\u{1ea0}'..='\u{1ef9}'
                )
            }) || ["và", "tính", "đọc", "kiểm", "hãy", "xuất", "tạo", "tổng"]
                .iter()
                .any(|s| matches(s))
            {
                "vi"
            } else {
                "en"
            };
            plan.guidance = w.workflow.clone();
            plan.lesson = w
                .lessons
                .iter()
                .find(|l| {
                    l.language == lang
                        && l.model.as_deref().is_none_or(|m| m == model)
                        && matches(&l.trigger)
                })
                .map(|l| l.text.clone());
            plan.required = w.required.clone();
            for name in &w.artifacts {
                let path = registry.workspace().root().join(name);
                let before = match path.try_exists() {
                    Ok(false) => None,
                    Ok(true) => Some(crate::achl::sha256_hex(&read_output(&path)?)),
                    Err(_) => return Err("adaptive: inaccessible output path".into()),
                };
                plan.artifacts.push((name.clone(), before));
            }
            if !w.artifacts.is_empty() {
                plan.guidance.push_str(&format!(
                    " Create or update these required files in the workspace root: {}.",
                    w.artifacts.join(", ")
                ));
            }
            let mut active = w.required.clone();
            for name in &w.tools {
                if compact && active.len() >= 5 {
                    break;
                }
                if visible.contains(name) && !active.contains(name) {
                    active.push(name.clone());
                }
            }
            plan.defer = visible
                .into_iter()
                .filter(|t| t != "tool_search" && !active.contains(t))
                .collect();
        }
        Ok(plan)
    }
}

fn read_output(path: &Path) -> Result<Vec<u8>, String> {
    crate::achl::read_regular_bounded(path, 8 * 1024 * 1024)
        .map_err(|_| "incomplete: missing, unsafe or oversized artifact".into())
}

impl Plan {
    pub fn progress(&self, stage: &str) -> AgentEvent {
        AgentEvent::AdaptiveProgress {
            family: self.family.clone(),
            stage: stage.into(),
            compact: self.compact,
            lesson: self.lesson.is_some(),
        }
    }
    pub fn check_artifacts(&self, root: &Path) -> Result<(), String> {
        for (name, before) in &self.artifacts {
            let bytes = read_output(&root.join(name))?;
            if bytes.iter().all(u8::is_ascii_whitespace)
                || before
                    .as_ref()
                    .is_some_and(|hash| hash == &crate::achl::sha256_hex(&bytes))
            {
                return Err("incomplete: empty or unchanged artifact".into());
            }
            if name.to_ascii_lowercase().ends_with(".json")
                && (crate::achl::reject_duplicate_json_keys(&bytes).is_err()
                    || serde_json::from_slice::<serde_json::Value>(&bytes).is_err())
            {
                return Err("incomplete: invalid JSON artifact".into());
            }
        }
        Ok(())
    }
    pub fn apply(&self, messages: &mut [Message]) -> Result<(), String> {
        let Some(Message::System {
            content: UserContent::Text(text),
            metadata,
        }) = messages.first_mut()
        else {
            return Err("adaptive: missing system message".into());
        };
        let style = if self.compact {
            "Use short steps and read evidence in small chunks."
        } else {
            "Keep source handles for verification."
        };
        let format = if self.require_json {
            " Return a single valid JSON object without Markdown."
        } else {
            ""
        };
        let guidance = format!(
            "<adaptive family={}>\n{} {}{}\n</adaptive>",
            self.family, self.guidance, style, format
        );
        let mut append = |key: &str, value: String| {
            text.push_str("\n\n");
            text.push_str(&value);
            if let Some(items) = metadata.get_mut("sections").and_then(|v| v.as_array_mut()) {
                items.push(serde_json::json!([key, value]));
            }
        };
        append("adaptive", guidance);
        if let Some(lesson) = &self.lesson {
            append("lesson", format!("<lesson>\n{lesson}\n</lesson>"));
        }
        Ok(())
    }
    pub fn check(&self, content: &[Block]) -> Result<(), &'static str> {
        let text: String = content
            .iter()
            .filter_map(|b| match b {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        if self.require_json {
            if crate::achl::reject_duplicate_json_keys(text.as_bytes()).is_err()
                || !serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v.is_object())
            {
                return Err("invalid_json");
            }
        } else if text.trim().is_empty() {
            return Err("empty_answer");
        }
        Ok(())
    }
}
