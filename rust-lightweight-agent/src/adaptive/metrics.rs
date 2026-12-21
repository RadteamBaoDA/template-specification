//! Request-scoped counters. Do not include task text or tool results.
use super::options::Options;
use crate::agent::usage::Usage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub const MICROS_PER_USD: u64 = 1_000_000;

/// Atomically deducts `upper` microdollars from `remaining` using checked subtraction.
/// Callers must hold the run synchronization boundary (e.g. `SharedBudget`'s mutex).
pub fn reserve(remaining: &mut u64, upper: u64) -> Result<(), String> {
    match remaining.checked_sub(upper) {
        Some(next) => {
            *remaining = next;
            Ok(())
        }
        None => Err("COST_BUDGET".to_owned()),
    }
}

#[derive(Debug)]
struct BudgetState {
    capped: bool,
    remaining_micros: u64,
    charged_micros: u64,
    active_reservations: BTreeMap<String, u64>,
    finalized_attempts: BTreeSet<String>,
    successful_reservations: u64,
    rejected_reservations: u64,
    uncertain_attempts: u64,
}

/// Shared, thread-safe integer-microdollar ledger shared across parent turns,
/// delegated subagents, adaptive auxiliary/refinement calls, and retries.
#[derive(Clone, Debug)]
pub struct SharedBudget {
    inner: Arc<Mutex<BudgetState>>,
    serial: Arc<AtomicU64>,
}

impl Default for SharedBudget {
    fn default() -> Self {
        Self::new_uncapped()
    }
}

impl SharedBudget {
    pub fn new_capped(cap_micros: u64) -> Self {
        Self {
            inner: Arc::new(Mutex::new(BudgetState {
                capped: true,
                remaining_micros: cap_micros,
                charged_micros: 0,
                active_reservations: BTreeMap::new(),
                finalized_attempts: BTreeSet::new(),
                successful_reservations: 0,
                rejected_reservations: 0,
                uncertain_attempts: 0,
            })),
            serial: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn new_uncapped() -> Self {
        Self {
            inner: Arc::new(Mutex::new(BudgetState {
                capped: false,
                remaining_micros: 0,
                charged_micros: 0,
                active_reservations: BTreeMap::new(),
                finalized_attempts: BTreeSet::new(),
                successful_reservations: 0,
                rejected_reservations: 0,
                uncertain_attempts: 0,
            })),
            serial: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn usd_to_micros(usd: f64) -> Result<u64, String> {
        if !usd.is_finite() || usd < 0.0 {
            return Err("COST_INVALID".to_owned());
        }
        let scaled = usd * (MICROS_PER_USD as f64);
        let rounded = scaled.round();
        // `u64::MAX as f64` rounds up to 2^64, so reject anything >= 2^64.
        let max_exclusive = (1u128 << 64) as f64;
        if !rounded.is_finite() || rounded < 0.0 || rounded >= max_exclusive {
            return Err("COST_OVERFLOW".to_owned());
        }
        Ok(rounded as u64)
    }

    pub fn is_capped(&self) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).capped
    }

    pub fn next_attempt_id(&self, prefix: &str) -> String {
        let id = self.serial.fetch_add(1, Ordering::Relaxed);
        format!("{prefix}-{id}")
    }

    pub fn reserve_attempt(
        &self,
        attempt_id: &str,
        upper_micros: Option<u64>,
    ) -> Result<(), String> {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if attempt_id.is_empty() {
            state.rejected_reservations = state.rejected_reservations.saturating_add(1);
            return Err("INVALID_ATTEMPT_ID".to_owned());
        }
        if state.active_reservations.contains_key(attempt_id) {
            state.rejected_reservations = state.rejected_reservations.saturating_add(1);
            return Err("DUPLICATE_ATTEMPT".to_owned());
        }
        if state.finalized_attempts.contains(attempt_id) {
            state.rejected_reservations = state.rejected_reservations.saturating_add(1);
            return Err("ATTEMPT_ALREADY_FINALIZED".to_owned());
        }
        if !state.capped {
            state
                .active_reservations
                .insert(attempt_id.to_owned(), upper_micros.unwrap_or(0));
            state.successful_reservations = state.successful_reservations.saturating_add(1);
            return Ok(());
        }
        let Some(upper) = upper_micros else {
            state.rejected_reservations = state.rejected_reservations.saturating_add(1);
            return Err("USAGE_UNAVAILABLE".to_owned());
        };
        if let Err(err) = reserve(&mut state.remaining_micros, upper) {
            state.rejected_reservations = state.rejected_reservations.saturating_add(1);
            return Err(err);
        }
        state.active_reservations.insert(attempt_id.to_owned(), upper);
        state.successful_reservations = state.successful_reservations.saturating_add(1);
        Ok(())
    }

    pub fn settle_attempt(&self, attempt_id: &str, actual_micros: u64) -> Result<(), String> {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.finalized_attempts.contains(attempt_id) {
            return Ok(());
        }
        let Some(upper) = state.active_reservations.get(attempt_id).copied() else {
            return Err("UNKNOWN_ATTEMPT".to_owned());
        };
        let new_charged = state
            .charged_micros
            .checked_add(actual_micros)
            .ok_or_else(|| "COST_OVERFLOW".to_owned())?;
        state.active_reservations.remove(attempt_id);
        state.finalized_attempts.insert(attempt_id.to_owned());
        state.charged_micros = new_charged;
        if state.capped {
            if actual_micros <= upper {
                let refund = upper - actual_micros;
                state.remaining_micros = state.remaining_micros.saturating_add(refund);
            } else {
                let overrun = actual_micros - upper;
                state.remaining_micros = state.remaining_micros.saturating_sub(overrun);
            }
        }
        Ok(())
    }

    /// On disconnect / missing usage / uncertain outcome: keep the reserved `upper`
    /// deducted (never refund uncertain spend) and mark the attempt finalized.
    pub fn retain_uncertain(&self, attempt_id: &str) {
        let mut state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if state.finalized_attempts.contains(attempt_id) {
            return;
        }
        if state.active_reservations.remove(attempt_id).is_some() {
            state.finalized_attempts.insert(attempt_id.to_owned());
            state.uncertain_attempts = state.uncertain_attempts.saturating_add(1);
        }
    }

    pub fn charged_micros(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .charged_micros
    }

    pub fn remaining_micros(&self) -> Option<u64> {
        let state = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        state.capped.then_some(state.remaining_micros)
    }

    pub fn successful_reservations(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .successful_reservations
    }

    pub fn rejected_reservations(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .rejected_reservations
    }

    pub fn uncertain_attempts(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .uncertain_attempts
    }
}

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
