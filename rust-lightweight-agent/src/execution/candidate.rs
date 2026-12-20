use super::workspace::Snapshot;
use crate::{
    agent::types::{Block, Message, StopReason},
    agent::usage::Usage,
    provider::{ModelProvider, ProviderRequest},
};
use serde_json::json;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
async fn collect<P: ModelProvider>(
    provider: &mut P,
    req: ProviderRequest,
    cancel: CancellationToken,
) -> Result<Message, String> {
    let run = async {
        let mut stream = provider.stream(req, cancel.clone()).await?;
        while stream.recv().await.is_some() {}
        stream.result().await.cloned().map_err(|e| e.to_string())
    };
    let result = tokio::select! {
     biased;
     _=cancel.cancelled()=>Err("Operation aborted".into()),
     r=tokio::time::timeout(Duration::from_secs(90),run)=>r.unwrap_or_else(|_|Err("candidate timeout".into()))
    };
    cancel.cancel();
    result
}

#[derive(Default)]
pub(crate) struct Branch {
    pub messages: Vec<Message>,
    pub requests: usize,
    pub calls: usize,
    pub tokens: u64,
    pub over: bool,
    pub cost_error: Option<&'static str>,
    pub complete: bool,
}
impl Branch {
    pub fn final_message(&self) -> Option<&Message> {
        self.messages.last().filter(|_| self.complete && !self.over)
    }
}
pub(crate) async fn run<P: ModelProvider>(
    provider: &mut P,
    mut request: ProviderRequest,
    ws: &Snapshot<'_>,
    budget: &crate::achl::ContextBudgetConfig,
    limit: Option<u64>,
    cost_limit: Option<f64>,
    cancel: CancellationToken,
) -> Branch {
    let mut b = Branch::default();
    let mut scratch = json!({});
    let mut cost = 0.;
    let until = tokio::time::Instant::now() + Duration::from_secs(90);
    for step in 0..=3 {
        if cost_limit.is_some_and(|cap| cost >= cap) {
            b.cost_error = Some("COST_BUDGET");
            break;
        }
        let estimate =
            crate::harness::estimate_achl_request_tokens(&request.messages, &request.tools, budget);
        if limit.is_some_and(|n| b.tokens.saturating_add(estimate) >= n) {
            b.over = true;
            break;
        }
        if estimate
            > budget
                .context_window
                .saturating_sub(budget.response_reserve)
                .saturating_sub(budget.safety_reserve)
            || cancel.is_cancelled()
        {
            break;
        }
        b.requests += 1;
        let Ok(Ok(msg)) = tokio::time::timeout_at(
            until,
            collect(provider, request.clone(), cancel.child_token()),
        )
        .await
        else {
            break;
        };
        b.messages.push(msg);
        let Some(
            msg @ Message::Assistant {
                content,
                metadata,
                stop_reason,
                ..
            },
        ) = b.messages.last()
        else {
            break;
        };
        let raw = metadata.get("usage");
        let receipt = raw.and_then(|r| serde_json::from_value::<Usage>(r.clone()).ok());
        if let Some(cap) = cost_limit {
            let Some(u) = receipt
                .as_ref()
                .filter(|u| u.cost.total_from_provider == Some(true) || u.cost.total > 0.)
            else {
                b.cost_error = Some("USAGE_UNAVAILABLE");
                break;
            };
            cost += u.cost.total;
            if cost > cap {
                b.cost_error = Some("COST_BUDGET");
                break;
            }
        }
        let used = receipt.map_or(0, |u| u.total_tokens);
        b.tokens = b.tokens.saturating_add(used);
        if limit.is_some_and(|n| {
            b.tokens > n || used == 0 || raw.is_some_and(|r| r["usageIncomplete"] == true)
        }) {
            b.over = true;
            break;
        }
        if *stop_reason == StopReason::Stop {
            b.complete = true;
            break;
        }
        if *stop_reason != StopReason::ToolUse {
            break;
        }
        let [Block::ToolCall(call)] = content.as_slice() else {
            break;
        };
        if !request
            .tools
            .iter()
            .any(|t| t["name"] == call.name || t["function"]["name"] == call.name)
        {
            break;
        }
        if call.name == "write" {
            b.complete = true;
            break;
        }
        if step == 3 {
            break;
        }
        b.calls += 1;
        let Ok(Some(text)) =
            tokio::time::timeout_at(until, ws.execute(call, &mut scratch, &cancel)).await
        else {
            break;
        };
        request.messages.push(msg.clone());
        request.messages.push(Message::ToolResult {
            tool_call_id: call.id.clone(),
            tool_name: call.name.clone(),
            content: vec![Block::Text {
                text,
                metadata: Default::default(),
            }],
            is_error: false,
            metadata: Default::default(),
        });
    }
    cancel.cancel();
    b
}
