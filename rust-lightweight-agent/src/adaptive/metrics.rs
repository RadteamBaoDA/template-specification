//! Request-scoped counters. Do not include task text or tool results.
use super::options::Options;
use crate::agent::usage::Usage;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    #[serde(default)]
    pub hard_gates_passed: Option<bool>,
    #[serde(default)]
    pub planned_assertions: usize,
    #[serde(default)]
    pub facts_observed: usize,
    #[serde(default)]
    pub indexed_lines: usize,
    #[serde(default)]
    pub required_sources: usize,
    #[serde(default)]
    pub rules_passed: usize,
    #[serde(default)]
    pub rules_failed: usize,
    #[serde(default)]
    pub rules_unknown: usize,
    #[serde(default)]
    pub rules_skipped: usize,
    #[serde(default)]
    pub source_count: usize,
    #[serde(default)]
    pub quality_score: Option<u8>,
    #[serde(default)]
    pub candidates: usize,
    #[serde(default)]
    pub discarded_tokens: u64,
    #[serde(default)]
    pub learning_eligible: bool,
    #[serde(default)]
    pub separate_reviewer: bool,
    #[serde(default)]
    pub auxiliary_cost: f64,
    #[serde(default)]
    pub task_cost: f64,
    #[serde(default)]
    pub task_cost_incomplete: bool,
    #[serde(default)]
    pub cost_incomplete: bool,
    #[serde(default)]
    pub document_calls: u8,
    #[serde(default)]
    pub vision_calls: u8,
    #[serde(default)]
    pub adversarial_calls: u8,
    #[serde(default)]
    pub candidate_tool_calls: usize,
    #[serde(default)]
    pub candidate_tokens: u64,
    #[serde(default)]
    pub abstained: bool,
    pub analysis_calls: u8,
    pub analysis_accepted: bool,
    pub verification_calls: u8,
    pub semantic_verified: Option<bool>,
    pub total_claims: usize,
    // Only the independent service can assign a business verdict.
    pub business_passed: (),
    pub supported: usize,
    pub contradicted: usize,
    pub unsupported: usize,
    pub missing_requirements: usize,
    pub failure_codes: Vec<String>,
    #[serde(default)]
    pub failure_categories: Vec<String>,
    pub auxiliary_tokens: u64,
    pub usage_incomplete: bool,
}
impl Metrics {
    pub(crate) fn charge(&mut self, receipt: Option<&Usage>, same_model: bool) {
        if let Some(u) = receipt
            && u.cost.total.is_finite()
            && u.cost.total >= 0.
            && (u.cost.total_from_provider == Some(true) || (same_model && u.cost.total > 0.))
        {
            self.task_cost += u.cost.total
        } else {
            self.task_cost_incomplete = true
        }
    }
    pub(crate) fn check_cost(
        &self,
        options: &Options,
        before_request: bool,
    ) -> Result<(), &'static str> {
        if let Some(cap) = options.task_limit {
            if self.task_cost_incomplete {
                return Err("USAGE_UNAVAILABLE");
            }
            if self.task_cost > cap || (before_request && self.task_cost >= cap) {
                return Err("COST_BUDGET");
            }
        }
        Ok(())
    }

    // Report measured checks only. A failed gate cannot be averaged away.
    pub(crate) fn finish(&mut self, outcome: &str) {
        if self.planned_assertions == 0 && self.semantic_verified.is_none() {
            return;
        }
        let complete = outcome == "completed"
            && self.rules_unknown == 0
            && self.rules_failed == 0
            && self.planned_assertions == self.rules_passed + self.rules_skipped
            && self.semantic_verified != Some(false);
        self.hard_gates_passed = Some(complete);
        // Report a weighted score over applicable dimensions. Never infer
        // evidence coverage or claim quality from an unchecked answer.
        let mut earned = 0;
        let mut weights = 0;
        let mut include = |weight: usize, passed: usize, total: usize| {
            if total > 0 {
                earned += weight * 100 * passed.min(total) / total;
                weights += weight;
            }
        };
        include(20, self.source_count, self.required_sources);
        if self.semantic_verified.is_some() {
            include(20, self.supported, self.total_claims);
            include(15, usize::from(self.contradicted == 0), 1);
            include(10, usize::from(self.missing_requirements == 0), 1);
        }
        include(
            25,
            self.rules_passed,
            self.planned_assertions.saturating_sub(self.rules_skipped),
        );
        include(5, usize::from(complete), 1);
        include(5, 1, self.candidates.max(1));
        if !complete {
            self.quality_score = Some(0)
        } else if self.rules_passed > 0 || self.semantic_verified == Some(true) {
            self.quality_score = Some((earned / weights) as u8);
        }
    }

    pub(super) fn unaccounted(&self, options: &Options) -> bool {
        (self.usage_incomplete && (options.token_limit.is_some() || options.cost_limit.is_some()))
            || (self.cost_incomplete && options.cost_limit.is_some())
    }
    pub(crate) fn code(&mut self, code: &str) {
        if self.failure_codes.len() < 16 && !self.failure_codes.iter().any(|c| c == code) {
            self.failure_codes.push(code.to_owned());
            let category = match code {
                "NUMERIC_CONTRADICTION"
                | "INVALID_ARITHMETIC"
                | "INVALID_NUMBER"
                | "UNIT_MISMATCH" => "numeric",
                "TEMPORAL_CONTRADICTION"
                | "INVALID_DATE"
                | "SUPERSEDED_EVIDENCE"
                | "NO_EFFECTIVE_VERSION" => "temporal",
                "MISSING_SOURCE" | "INCOMPLETE_SOURCE" | "SOURCE_CHANGED" | "EVIDENCE_LIMIT" => {
                    "document"
                }
                "BUSINESS_RULE_FAILED" | "RULE_UNKNOWN" => "business",
                "REPAIR_REGRESSION" => "repair",
                "UNSUPPORTED_CLAIM" | "CONTRADICTED_CLAIM" | "SOURCE_CONFLICT"
                | "FACT_MISMATCH" => "grounding",
                "MISSING_REQUIREMENT" => "coverage",
                "INVALID_DOCUMENT_ROLE"
                | "INVALID_OBSERVATION"
                | "INVALID_VISION_RESULT"
                | "VISION_LIMIT"
                | "DOCUMENT_LIMIT" => "document",
                "TOKEN_BUDGET"
                | "COST_BUDGET"
                | "VERIFICATION_BUDGET"
                | "CONTEXT_LIMIT"
                | "REVIEW_LIMIT" => "budget",
                "PINNED_CONTRACT" | "INVALID_TASK_SPEC" | "INVALID_VERIFICATION_PLAN" => "planning",
                _ => "runtime",
            };
            if !self.failure_categories.iter().any(|s| s == category) {
                self.failure_categories.push(category.into())
            }
        }
    }
}
