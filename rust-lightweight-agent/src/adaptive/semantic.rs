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
                let m = match self.options.analyzer.as_deref() {
                    Some(m) if !m.trim().is_empty() => m,
                    _ if self.options.strict_models => return Err("ANALYZER_MODEL_REQUIRED"),
                    _ => self.model,
                };
                metrics.analysis_calls += 1;
                m
            }
            Phase::Document => {
                if metrics.document_calls >= 16 {
                    return Err("DOCUMENT_LIMIT");
                }
                let m = match self.options.analyzer.as_deref() {
                    Some(m) if !m.trim().is_empty() => m,
                    _ if self.options.strict_models => return Err("ANALYZER_MODEL_REQUIRED"),
                    _ => self.model,
                };
                metrics.document_calls += 1;
                m
            }
            Phase::Vision(image) => {
                if metrics.vision_calls >= 16 {
                    return Err("VISION_LIMIT");
                }
                let m = self
                    .options
                    .vision
                    .as_deref()
                    .filter(|m| !m.trim().is_empty())
                    .ok_or("VISION_MODEL_REQUIRED")?;
                metrics.vision_calls += 1;
                content = UserContent::Blocks(vec![
                    Block::Text {
                        text: body,
                        metadata: Default::default(),
                    },
                    image,
                ]);
                m
            }
            Phase::Verification => {
                let m = match self.options.reviewer_model.as_deref() {
                    Some(m) if !m.trim().is_empty() => m,
                    _ if self.options.strict_models => return Err("REVIEWER_MODEL_REQUIRED"),
                    _ => self.model,
                };
                metrics.verification_calls += 1;
                metrics.separate_reviewer = m != self.model;
                m
            }
            Phase::Adversarial => {
                let m = match self.options.adversary.as_deref() {
                    Some(m) if !m.trim().is_empty() => m,
                    _ if self.options.strict_models => return Err("ADVERSARIAL_MODEL_REQUIRED"),
                    _ => self.model,
                };
                metrics.adversarial_calls += 1;
                metrics.verification_calls += 1;
                m
            }
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::{EventStream, event_stream};
    use std::num::NonZeroUsize;

    struct CountingProvider {
        calls: usize,
    }

    impl ModelProvider for CountingProvider {
        async fn stream(
            &mut self,
            request: ProviderRequest,
            _cancel: CancellationToken,
        ) -> Result<EventStream<serde_json::Value, Message>, String> {
            self.calls += 1;
            let (mut sink, stream) = event_stream(NonZeroUsize::new(2).unwrap(), |_| None);
            sink.end(Some(Message::Assistant {
                content: vec![Block::Text {
                    text: format!(r#"{{"model":"{}"}}"#, request.model),
                    metadata: Default::default(),
                }],
                stop_reason: StopReason::Stop,
                metadata: serde_json::json!({
                    "usage": {"inputTokens": 1, "outputTokens": 1, "totalTokens": 2}
                })
                .as_object()
                .unwrap()
                .clone(),
            }));
            Ok(stream)
        }
    }

    #[tokio::test]
    async fn strict_models_fail_closed_without_fallback() {
        let mut options = Options::default();
        options.configure("--strict-models", "true").unwrap();
        let mut provider = CountingProvider { calls: 0 };
        let mut usage = UsageTotals::default();
        let cancel = CancellationToken::new();
        let mut metrics = Metrics::default();
        let mut aux = Auxiliary {
            options: &options,
            provider: &mut provider,
            model: "solver",
            window: 8192,
            usage: &mut usage,
            cancel: &cancel,
        };
        let cases = vec![
            (Phase::Analysis, "ANALYZER_MODEL_REQUIRED"),
            (Phase::Document, "ANALYZER_MODEL_REQUIRED"),
            (
                Phase::Vision(Block::Image {
                    data: "aGVsbG8=".into(),
                    mime_type: "image/png".into(),
                }),
                "VISION_MODEL_REQUIRED",
            ),
            (Phase::Verification, "REVIEWER_MODEL_REQUIRED"),
            (Phase::Adversarial, "ADVERSARIAL_MODEL_REQUIRED"),
        ];
        for (phase, expected) in cases {
            let err = aux
                .ask::<serde_json::Value>("check", serde_json::json!({}), &mut metrics, phase)
                .await
                .unwrap_err();
            assert_eq!(err, expected);
        }
        assert_eq!(aux.provider.calls, 0);
        assert_eq!(metrics.analysis_calls, 0);
        assert_eq!(metrics.document_calls, 0);
        assert_eq!(metrics.vision_calls, 0);
        assert_eq!(metrics.verification_calls, 0);
        assert_eq!(metrics.adversarial_calls, 0);
    }

    #[tokio::test]
    async fn non_strict_models_preserve_fallback() {
        let options = Options::default();
        let mut provider = CountingProvider { calls: 0 };
        let mut usage = UsageTotals::default();
        let cancel = CancellationToken::new();
        let mut metrics = Metrics::default();
        let mut aux = Auxiliary {
            options: &options,
            provider: &mut provider,
            model: "solver",
            window: 8192,
            usage: &mut usage,
            cancel: &cancel,
        };
        let out: serde_json::Value = aux
            .ask("check", serde_json::json!({}), &mut metrics, Phase::Verification)
            .await
            .unwrap();
        assert_eq!(out["model"], "solver");
        assert_eq!(aux.provider.calls, 1);
        assert!(!metrics.separate_reviewer);
    }
}
