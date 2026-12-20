//! Request-local state. Source contents and call IDs are never exported to metrics.
use super::{Plan, response::ResponseError};
use crate::agent::types::{AgentEvent, AgentToolResult, Fields};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

struct ReadSnapshot {
    call_id: String,
    digest: String,
    changed: bool,
}

#[derive(Default)]
pub(crate) struct AdaptiveActivity {
    source: Option<ReadSnapshot>,
    pub(crate) semantic: super::semantic::Metrics,
    pub(crate) semantic_enabled: bool,
    pub(crate) review: crate::verification::semantic::Review,
    pub(crate) format_passed: Option<bool>,
    pub(crate) evidence_verified: Option<bool>,
    pub(crate) read_value: Option<i128>,
    pub(crate) requests: usize,
    pub(crate) tool_calls: usize,
    pub(crate) tool_errors: usize,
    pub(crate) compressed: usize,
    pub(crate) checks: usize,
    pub(crate) failures: BTreeSet<String>,
    pub(crate) milestone: usize,
    pub(crate) repeated: usize,
    pub(crate) written: BTreeMap<String, String>,
    pub(crate) draft: Option<BTreeMap<String, Vec<u8>>>,
    pub(crate) attempted: bool,
    pub(crate) repair_target: Option<String>,
}

impl AdaptiveActivity {
    pub(crate) fn key(name: &str, args: &Fields) -> String {
        crate::achl::sha256_hex(&serde_json::to_vec(&(name, args)).unwrap_or_default())
    }
    pub(crate) fn metrics(
        &self,
        outcome: &str,
        repairing: bool,
        retried: bool,
        started: Instant,
    ) -> AgentEvent {
        AgentEvent::AdaptiveMetrics {
            semantic: self.semantic_enabled.then(|| {
                let mut stats = self.semantic.clone();
                stats.finish(outcome);
                stats
            }),
            outcome: outcome.to_owned(),
            format_passed: self.format_passed,
            evidence_verified: self.evidence_verified,
            milestones_completed: self.milestone,
            requests: self.requests
                + usize::from(self.semantic.document_calls)
                + usize::from(self.semantic.vision_calls)
                + usize::from(self.semantic.analysis_calls)
                + usize::from(self.semantic.verification_calls),
            tool_calls: self.tool_calls,
            tool_errors: self.tool_errors,
            retries: usize::from(retried),
            repairs: usize::from(repairing),
            checks: self.checks,
            compressed_observations: self.compressed,
            elapsed_ms: started.elapsed().as_millis() as u64,
        }
    }
    pub(crate) fn record_validation(&mut self, plan: &Plan, failure: Option<ResponseError>) {
        self.format_passed = Some(!matches!(failure, Some(ResponseError::Format(_))));
        self.evidence_verified = if plan.verified_integer.is_some() || self.read_value.is_some() {
            match failure {
                Some(ResponseError::Format(_)) => None,
                Some(ResponseError::Mismatch) => Some(false),
                None => Some(true),
            }
        } else if !plan.checks.is_empty() {
            Some(true)
        } else {
            None
        };
    }

    pub(crate) fn advance(
        &mut self,
        milestones: &[String],
        name: &str,
        failed: bool,
    ) -> Option<usize> {
        if failed
            || milestones
                .get(self.milestone)
                .is_none_or(|next| next != name)
        {
            return None;
        }
        self.milestone += 1;
        Some(self.milestone)
    }

    pub(crate) fn observe_read(
        &mut self,
        plan: &Plan,
        id: &str,
        args: &Fields,
        result: &AgentToolResult,
    ) {
        let Some(binding) = &plan.source_call else {
            return;
        };
        let Some(path) = args.get("path").and_then(|p| p.as_str()) else {
            return;
        };
        if id.is_empty() || path.trim_start_matches("./") != binding.path {
            return;
        }
        let Some(evidence) = plan.check_read(result) else {
            return;
        };
        let digest = evidence.digest;
        if let Some(old) = &mut self.source {
            if old.digest != digest || old.call_id == id {
                old.changed = true;
                self.read_value = None;
            }
            return;
        }
        self.source = Some(ReadSnapshot {
            call_id: id.to_owned(),
            digest,
            changed: false,
        });
        self.read_value = evidence.value;
    }

    pub(crate) fn check_source(&self, plan: &Plan) -> Result<(), String> {
        if plan.source_call.is_none() {
            return Ok(());
        }
        match &self.source {
            Some(s) if s.changed => Err("incomplete: source_changed".into()),
            None => Err("incomplete: missing complete source read".into()),
            _ => Ok(()),
        }
    }
}
