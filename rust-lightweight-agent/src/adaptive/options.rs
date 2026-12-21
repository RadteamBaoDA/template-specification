//! Standalone adaptive policy and CLI validation.
use super::Analysis;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Verification {
    #[default]
    Off,
    Auto,
    Required,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub hybrid: bool,
    pub force_llm: bool,
    pub documents: bool,
    pub analyzer: Option<String>,
    pub adversary: Option<String>,
    pub vision: Option<String>,
    /// Opt-in strict role-model selection: when `true`, auxiliary calls fail closed
    /// instead of silently falling back to the primary solver model.
    pub strict_models: bool,
    pub scope: crate::execution::Scope,
    /// Repair candidate budget (separate from task analysis/verification budgets).
    pub candidate_tokens: Option<u64>,
    pub candidate_image: Option<String>,
    /// Repair candidate count (separate from task recursion and auxiliary call budgets).
    pub candidates: usize,
    pub parallel: bool,
    pub verification: Verification,
    /// Task analysis call budget (separate from repair attempts).
    pub analysis_calls: u8,
    /// Verification call budget (separate from repair attempts).
    pub verification_calls: u8,
    /// Bounded repair attempt budget (separate from task recursion and analysis calls).
    pub repairs: u8,
    pub reviewer_model: Option<String>,
    pub token_limit: Option<u64>,
    pub cost_limit: Option<f64>,
    pub task_limit: Option<f64>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            hybrid: false,
            force_llm: false,
            documents: false,
            analyzer: None,
            adversary: None,
            vision: None,
            strict_models: false,
            scope: Default::default(),
            candidate_tokens: None,
            candidate_image: None,
            candidates: 1,
            parallel: false,
            verification: Verification::Off,
            analysis_calls: 1,
            verification_calls: 3,
            repairs: 1,
            reviewer_model: None,
            token_limit: None,
            cost_limit: None,
            task_limit: None,
        }
    }
}
impl Options {
    pub(crate) fn configure(&mut self, flag: &str, value: &str) -> Result<(), String> {
        let invalid = || format!("invalid value for {flag}");
        let count = |limit: u8| {
            value
                .parse::<u8>()
                .ok()
                .filter(|v| *v <= limit)
                .ok_or_else(invalid)
        };
        match flag {
            "--max-candidates" => {
                self.candidates = match count(3)? {
                    0 => return Err(invalid()),
                    n => usize::from(n),
                }
            }
            "--refinement" => {
                self.parallel = match value {
                    "parallel" => true,
                    "sequential" => false,
                    _ => return Err(invalid()),
                }
            }
            "--task-analysis" => {
                self.force_llm = value == "llm";
                self.hybrid = match value {
                    "local" => false,
                    "hybrid" | "llm" => true,
                    _ => return Err(invalid()),
                }
            }
            "--semantic-verification" => {
                self.verification = match value {
                    "off" => Verification::Off,
                    "auto" => Verification::Auto,
                    "required" => Verification::Required,
                    _ => return Err(invalid()),
                }
            }
            "--document-analysis" => {
                self.documents = match value {
                    "required" => true,
                    "off" => false,
                    _ => return Err(invalid()),
                }
            }
            "--refinement-scope" => {
                self.scope = match value {
                    "answer" => Default::default(),
                    "readonly" => crate::execution::Scope::Readonly,
                    "isolated" => crate::execution::Scope::Isolated,
                    _ => return Err(invalid()),
                }
            }
            "--max-candidate-tokens" => {
                self.candidate_tokens = Some(value.parse().map_err(|_| invalid())?)
            }
            "--candidate-image"
                if value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                self.candidate_image = Some(value.to_ascii_lowercase())
            }
            "--analyzer-model" | "--adversarial-model" | "--vision-model" | "--reviewer-model"
                if !value.trim().is_empty()
                    && value.len() <= 256
                    && !value.chars().any(char::is_control) =>
            {
                let slot = match flag {
                    "--analyzer-model" => &mut self.analyzer,
                    "--vision-model" => &mut self.vision,
                    "--adversarial-model" => &mut self.adversary,
                    _ => &mut self.reviewer_model,
                };
                *slot = Some(value.to_owned())
            }
            "--max-auxiliary-tokens" => {
                self.token_limit = Some(value.parse().map_err(|_| invalid())?)
            }
            "--max-task-cost" | "--max-auxiliary-cost" => {
                let slot = if flag == "--max-task-cost" {
                    &mut self.task_limit
                } else {
                    &mut self.cost_limit
                };
                *slot = Some(
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite() && *v >= 0.)
                        .ok_or_else(invalid)?,
                )
            }
            "--strict-models" => {
                self.strict_models = match value {
                    "true" | "1" | "on" | "yes" => true,
                    "false" | "0" | "off" | "no" => false,
                    _ => return Err(invalid()),
                }
            }
            "--max-analysis-calls" => self.analysis_calls = count(1)?,
            "--max-verification-calls" => self.verification_calls = count(12)?,
            "--max-repair-attempts" => self.repairs = count(1)?,
            _ => return Err(invalid()),
        }
        Ok(())
    }
    pub(crate) fn validate(&self) -> Result<(), String> {
        if !(1..=3).contains(&self.candidates) {
            return Err("expected 1 to 3 candidates".into());
        }
        if self.force_llm && (!self.hybrid || self.analysis_calls == 0) {
            return Err("llm requires an analysis call".into());
        }
        if self.adversary.is_none() && self.verification_calls > 3 {
            return Err("more than three calls requires adversarial review".into());
        }
        if self.adversary.is_some()
            && (self.verification != Verification::Required || self.verification_calls < 2)
        {
            return Err("adversarial review requires required verification and two calls".into());
        }
        if (self.scope != crate::execution::Scope::Answer || self.candidate_tokens.is_some())
            && self.candidates < 2
        {
            return Err("candidate options require --max-candidates 2 or 3".into());
        }
        if self.candidate_image.is_some() && self.scope != crate::execution::Scope::Isolated {
            return Err("candidate image requires isolated scope".into());
        }
        if self.strict_models {
            let missing = |slot: &Option<String>| slot.as_deref().is_none_or(|m| m.trim().is_empty());
            if (self.force_llm || self.documents) && missing(&self.analyzer) {
                return Err("ANALYZER_MODEL_REQUIRED: strict models requires --analyzer-model".into());
            }
            if self.verification == Verification::Required && missing(&self.reviewer_model) {
                return Err("REVIEWER_MODEL_REQUIRED: strict models requires --reviewer-model".into());
            }
        }
        Ok(())
    }
    pub(crate) fn enabled(&self) -> bool {
        self.task_limit.is_some()
            || self.documents
            || self.vision.is_some()
            || self.hybrid
            || self.candidates > 1
            || self.verification != Verification::Off
    }
    pub(crate) fn verify(&self, a: &Analysis) -> bool {
        match self.verification {
            Verification::Off => false,
            Verification::Required => true,
            Verification::Auto => {
                a.complexity == "high"
                    || !a.secondary.is_empty()
                    || matches!(a.family.as_str(), "legal" | "professional")
                    || a.intent == "verify"
            }
        }
    }
}
