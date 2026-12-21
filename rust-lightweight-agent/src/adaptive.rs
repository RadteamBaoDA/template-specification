//! Request-local adaptation. Selection changes guidance and visibility, never grants.
pub(crate) mod activity;
mod analysis;
mod composition;
pub(crate) mod document_analysis;
pub mod metrics;
mod options;
mod planner;
mod policy;
pub(crate) mod refinement;
mod response;
pub mod semantic;
mod semantic_analysis;
mod skill_selection;
pub mod task_spec;
use crate::agent::types::{AgentEvent, Message, UserContent};
use crate::tools::ToolRegistry;
use crate::verification::Check;
pub use analysis::Analysis;
use analysis::Profile;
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
    #[serde(default, rename = "verificationPlan")]
    rules: Option<crate::verification::rules::Program>,
    #[serde(default)]
    response: Option<response::Contract>,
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
    steps: Vec<String>,
    #[serde(default)]
    milestones: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Adaptive {
    mode: String,
    revision: String,
    digest: String,
    profiles: BTreeMap<String, Profile>,
    catalog: BTreeMap<String, Workflow>,
    pub require_json: bool,
    pub options: semantic::Options,
}

#[derive(Clone, Debug)]
pub(crate) struct Plan {
    pub programs: Vec<crate::verification::rules::Program>,
    arithmetic_hint: bool,
    all_sheets: bool,
    inline_evidence: bool,
    contract: response::Contract,
    pub inline_number: bool,
    pub(crate) verified_integer: Option<i128>,
    source_call: Option<response::SourceCall>,
    pub family: String,
    pub analysis: Analysis,
    pub spec: Option<semantic::TaskSpec>,
    pub verify_semantics: bool,
    pub options: semantic::Options,
    pub revision: String,
    pub steps: Vec<String>,
    pub milestones: Vec<String>,
    pub(super) profile: Profile,
    pub checks: Vec<Check>,
    pub repair: bool,
    sources: BTreeMap<String, String>,
    pub compact: bool,
    pub guidance: String,
    pub lesson: Option<String>,
    pub defer: Vec<String>,
    pub required: Vec<String>,
    artifacts: Vec<(String, Option<String>)>,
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
    schema: u8,
    revision: String,
    workflows: BTreeMap<String, Workflow>,
    #[serde(default)]
    profiles: BTreeMap<String, Profile>,
}

impl Adaptive {
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn revision(&self) -> &str {
        &self.revision
    }
    pub fn load(
        mode: &str,
        path: &Path,
        expected: Option<&str>,
        fallback: bool,
    ) -> Result<Self, String> {
        // Only absence can select the built-in baseline. Malformed, unreadable or
        // mismatched releases are never silently replaced.
        let selected = if fallback && !path.try_exists().map_err(|e| e.to_string())? {
            Self::new(mode)?
        } else {
            Self::from_file(mode, path)?
        };
        if expected.is_some_and(|v| !v.eq_ignore_ascii_case(selected.digest())) {
            return Err("adaptive catalog digest mismatch".into());
        }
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
        let digest = crate::achl::sha256_hex(raw.as_bytes());
        let json: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let (catalog, revision, profiles) = if json.get("schema").is_some() {
            let release: Release = serde_json::from_value(json).map_err(|e| e.to_string())?;
            if release.schema != 1
                || release.revision.is_empty()
                || release.revision.len() > 64
                || !release
                    .revision
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            {
                return Err("invalid adaptive revision".into());
            }
            for profile in release.profiles.values() {
                if profile
                    .max_candidates
                    .is_some_and(|v| !(1..=3).contains(&v))
                    || profile.max_visible.is_some_and(|n| !(1..=128).contains(&n))
                    || profile
                        .ascii_chars_per_token
                        .is_some_and(|n| !(1..=8).contains(&n))
                    || profile
                        .non_ascii_tokens_per_char
                        .is_some_and(|n| !(1..=6).contains(&n))
                    || profile.response_reserve == Some(0)
                {
                    return Err("invalid adaptive profile".into());
                }
            }
            (release.workflows, release.revision, release.profiles)
        } else {
            (
                serde_json::from_value(json).map_err(|e| e.to_string())?,
                format!("catalog-{}", &digest[..12]),
                BTreeMap::new(),
            )
        };
        if catalog.is_empty() || (mode != "auto" && !catalog.contains_key(mode)) {
            return Err("unknown adaptive family".into());
        }
        for (name, w) in &catalog {
            if let Some(rules) = &w.rules {
                rules.validate(None)?;
            }
            for check in &w.checks {
                check.validate(&w.artifacts)?;
            }
            if w.milestones.len() > 16
                || w.milestones.iter().any(|n| !w.required.contains(n))
                || w.checks.len() > 16
                || w.steps.len() > 12
                || w.steps.iter().any(|s| s.trim().is_empty() || s.len() > 160)
                || w.artifacts
                    .iter()
                    .map(|n| n.to_lowercase())
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != w.artifacts.len()
                || (w.repair
                    && (w.artifacts.is_empty() || !w.required.iter().any(|t| t == "write")))
            {
                return Err("invalid adaptive checks, steps or repair policy".into());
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
            mode: mode.into(),
            revision,
            digest,
            profiles,
            catalog,
            require_json: false,
            options: Default::default(),
        })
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
    pub fn snapshot(&self, root: &Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
        let mut files = BTreeMap::new();
        for (name, before) in &self.artifacts {
            let bytes = read_output(&root.join(name))?;
            let reference = self
                .checks
                .iter()
                .any(|c| matches!(c,Check::CodeBoundary{allowed,..} if !allowed.contains(name)));
            if !reference
                && before
                    .as_ref()
                    .is_some_and(|hash| hash == &crate::achl::sha256_hex(&bytes))
            {
                return Err("incomplete: empty or unchanged artifact".into());
            }
            files.insert(name.clone(), bytes);
        }
        Ok(files)
    }
    pub fn verify(&self, root: &Path, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
        for (name, pinned) in &self.sources {
            if &crate::achl::sha256_hex(&read_output(&root.join(name))?) != pinned {
                return Err("source_changed".into());
            }
        }
        for (name, bytes) in files {
            if bytes.iter().all(u8::is_ascii_whitespace) {
                return Err("empty_artifact".into());
            }
            if name.to_ascii_lowercase().ends_with(".json")
                && (crate::achl::reject_duplicate_json_keys(bytes).is_err()
                    || serde_json::from_slice::<serde_json::Value>(bytes).is_err())
            {
                return Err("invalid_json_artifact".into());
            }
        }
        for check in &self.checks {
            check.verify(root, files)?
        }
        Ok(())
    }
    pub fn apply(
        &self,
        messages: &mut [Message],
        repairing: bool,
        read_value: Option<i128>,
    ) -> Result<(), String> {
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
        let format = match self.contract {
            response::Contract::IntegerAnswer => {
                r#" Return only {"answer": N} with one integer and no extra fields."#
            }
            response::Contract::JsonObject => {
                " Return a single valid JSON object without Markdown."
            }
            _ => "",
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
        if let Some(value) = self.verified_integer.filter(|_| !repairing) {
            append(
                "arithmetic",
                format!(
                    "Local checked integer evaluation of the supplied function returned {value}. Check the arithmetic and retain the sign."
                ),
            );
        }
        if let Some(lesson) = &self.lesson {
            append("lesson", format!("<lesson>\n{lesson}\n</lesson>"));
        }
        // This is a per-request projection. Keep the original transcript and tool outputs intact.
        if !repairing
            && let Some(Message::User {
                content: UserContent::Text(task),
                ..
            }) = messages
                .iter_mut()
                .rev()
                .find(|m| matches!(m, Message::User { .. }))
        {
            if self.inline_number && self.family == "code" {
                task.push_str("\n\n[Workflow] Respect operator precedence. Substitute only the parameter. Leave independent constants unchanged. Make one calculator call at a time.");
            }
            if self.inline_evidence {
                task.push_str("\n\n[Workflow] Use the supplied text as evidence. No external files or browser are needed to analyze the supplied data.");
            }
            if self.arithmetic_hint && read_value.is_none() {
                task.push_str(if self.all_sheets {
                    "\n\n[Workflow] Use calculator to sum visible and hidden detail rows. Wait for each result."
                } else {
                    "\n\n[Workflow] Use calculator for each arithmetic operation and wait for each result before continuing."
                });
            }
            if let Some(value) = read_value {
                task.push_str(&format!("\n\n[Workflow] The checked arithmetic result from the source is {value}. Use this signed value in the requested JSON."));
            }
            if self.contract == response::Contract::Integer {
                task.push_str("\n\n[Output format] Return one integer only.");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
