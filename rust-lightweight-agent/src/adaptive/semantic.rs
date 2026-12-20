//! Tool-free auxiliary calls. The provider, model, permissions and cost accounting stay with the host.
pub use super::task_spec::TaskSpec;
pub use super::{
    metrics::Metrics,
    options::{Options, Verification},
};
use crate::agent::types::{Block, Message, StopReason, UserContent};
use crate::agent::usage::{Usage, UsageTotals, add_usage_to_totals};
pub use crate::execution::Scope;
use crate::provider::{ModelProvider, ProviderRequest};
use serde::de::DeserializeOwned;
use tokio_util::sync::CancellationToken;

pub(crate) enum Phase {
    Analysis,
    Document,
    Vision(Block),
    Adversarial,
    Verification,
}

pub(crate) struct Auxiliary<'a, P> {
    pub options: &'a Options,
    pub provider: &'a mut P,
    pub model: &'a str,
    pub window: u64,
    pub usage: &'a mut UsageTotals,
    pub cancel: &'a CancellationToken,
}
impl<P: ModelProvider> Auxiliary<'_, P> {
    pub async fn ask<T: DeserializeOwned>(
        &mut self,
        instruction: &str,
        payload: serde_json::Value,
        metrics: &mut Metrics,
        phase: Phase,
    ) -> Result<T, &'static str> {
        metrics.check_cost(self.options, true)?;
        let body = payload.to_string();
        let visual = if let Phase::Vision(Block::Image { data, .. }) = &phase {
            data.len() as u64
        } else {
            0
        };
        if self.options.token_limit.is_some_and(|limit| {
            metrics
                .auxiliary_tokens
                .saturating_add(visual)
                .saturating_add((body.len() + instruction.len()) as u64)
                >= limit
        }) {
            return Err("TOKEN_BUDGET");
        }

        if self
            .options
            .cost_limit
            .is_some_and(|max| metrics.auxiliary_cost >= max)
        {
            return Err("COST_BUDGET");
        }
        if metrics.unaccounted(self.options) {
            return Err("USAGE_UNAVAILABLE");
        }
        if body.len() > 48000
            || ((body.len() + instruction.len()) as u64).div_ceil(2) + 1024 > self.window
        {
            return Err("CONTEXT_LIMIT");
        }
        if self.cancel.is_cancelled() {
            return Err("CANCELLED");
        }
        let mut content = UserContent::Text(body.clone());
        let model = match phase {
            Phase::Analysis => {
                metrics.analysis_calls += 1;
                self.options.analyzer.as_deref()
            }
            Phase::Document => {
                if metrics.document_calls >= 16 {
                    return Err("DOCUMENT_LIMIT");
                }
                metrics.document_calls += 1;
                self.options.analyzer.as_deref()
            }
            Phase::Vision(image) => {
                if metrics.vision_calls >= 16 {
                    return Err("VISION_LIMIT");
                }
                metrics.vision_calls += 1;
                content = UserContent::Blocks(vec![
                    Block::Text {
                        text: body,
                        metadata: Default::default(),
                    },
                    image,
                ]);
                Some(
                    self.options
                        .vision
                        .as_deref()
                        .ok_or("VISION_MODEL_REQUIRED")?,
                )
            }
            Phase::Verification => {
                metrics.verification_calls += 1;
                metrics.separate_reviewer = self
                    .options
                    .reviewer_model
                    .as_deref()
                    .is_some_and(|m| m != self.model);
                self.options.reviewer_model.as_deref()
            }
            Phase::Adversarial => {
                metrics.adversarial_calls += 1;
                metrics.verification_calls += 1;
                self.options.adversary.as_deref()
            }
        }
        .unwrap_or(self.model);
        let token = self.cancel.child_token();
        let req = ProviderRequest {
            model: model.into(),
            thinking_level: "off".into(),
            tools: vec![],
            messages: vec![
                Message::System {
                    content: UserContent::Text(instruction.into()),
                    metadata: Default::default(),
                },
                Message::User {
                    content,
                    metadata: Default::default(),
                },
            ],
        };
        let request = async {
            let mut stream = self
                .provider
                .stream(req, token.clone())
                .await
                .map_err(|_| "PROVIDER_ERROR")?;
            while stream.recv().await.is_some() {}
            stream.result().await.cloned().map_err(|_| "PROVIDER_ERROR")
        };
        let result = tokio::select! {
            biased;
            _=self.cancel.cancelled()=>Err("CANCELLED"),
            r=tokio::time::timeout(std::time::Duration::from_secs(90),request)=>r.unwrap_or(Err("PROVIDER_TIMEOUT")),
        };
        token.cancel();
        let Ok(Message::Assistant {
            content,
            stop_reason,
            metadata,
        }) = result
        else {
            metrics.usage_incomplete = true;
            return Err(result.err().unwrap_or("INVALID_RESPONSE"));
        };
        if let Some(raw) = metadata.get("usage")
            && let Ok(u) = serde_json::from_value::<Usage>(raw.clone())
        {
            add_usage_to_totals(self.usage, &u).map_err(|_| "USAGE_OVERFLOW")?;
            metrics.charge(Some(&u), model == self.model);
            if u.cost.total_from_provider == Some(true)
                || (model == self.model && u.cost.total > 0.0)
            {
                metrics.auxiliary_cost += u.cost.total;
            } else {
                metrics.cost_incomplete = true
            }
            metrics.auxiliary_tokens = metrics.auxiliary_tokens.saturating_add(u.total_tokens);
            metrics.usage_incomplete |= raw["usageIncomplete"] == true || u.total_tokens == 0;
        } else {
            metrics.usage_incomplete = true;
            metrics.charge(None, false);
        }
        metrics.check_cost(self.options, false)?;
        if metrics.unaccounted(self.options) {
            return Err("USAGE_UNAVAILABLE");
        }
        if self
            .options
            .token_limit
            .is_some_and(|max| metrics.auxiliary_tokens > max)
        {
            return Err("TOKEN_BUDGET");
        }
        if self
            .options
            .cost_limit
            .is_some_and(|max| metrics.auxiliary_cost > max)
        {
            return Err("COST_BUDGET");
        }
        let [Block::Text { text, .. }] = content.as_slice() else {
            return Err("INVALID_RESPONSE");
        };
        if stop_reason != StopReason::Stop
            || text.len() > 16384
            || !text.trim_start().starts_with('{')
        {
            return Err("INVALID_RESPONSE");
        }
        crate::achl::reject_duplicate_json_keys(text.as_bytes()).map_err(|_| "INVALID_RESPONSE")?;
        serde_json::from_str(text).map_err(|_| "INVALID_RESPONSE")
    }
}
