//! Product adapter binding the pure `Engine` guard to the turn/tool execution loop.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{
    agent::{
        events::EventStream,
        tools::{ToolBlock, Tools},
        turn::{Agent, Decision, run_agent_loop},
        types::{AgentContext, AgentEvent, AgentToolResult, Block, Fields, Message, ToolCall},
    },
    context::{Budget, PackedContext},
    engine::{Engine, Input, State},
    plan::{Item as PlanItem, Plan},
    wire::{Action, Fault, Task},
};

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRequest {
    pub messages: Vec<Message>,
    pub explore_call: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckedActionResult {
    pub content: Vec<Block>,
    pub evidence_ids: Vec<String>,
    pub details: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunOutcome {
    pub state: State,
    pub events: Vec<AgentEvent>,
    pub messages: Vec<Message>,
    pub explore_calls: u32,
    pub tool_calls: u32,
}

#[allow(async_fn_in_trait)]
pub trait ProductHost {
    async fn stream_model(
        &mut self,
        request: ModelRequest,
        cancel: CancellationToken,
    ) -> Result<EventStream<Value, Message>, Fault>;

    async fn execute_action(
        &mut self,
        call_id: &str,
        action: &Action,
        cancel: CancellationToken,
    ) -> Result<CheckedActionResult, Fault>;

    async fn request_worker_context(
        &mut self,
        evidence: &BTreeSet<String>,
        cancel: CancellationToken,
    ) -> Result<PackedContext, Fault>;

    async fn generate_candidate(
        &mut self,
        context: &PackedContext,
        cancel: CancellationToken,
    ) -> Result<Vec<u8>, Fault>;

    async fn submit_candidate(
        &mut self,
        candidate: Vec<u8>,
        cancel: CancellationToken,
    ) -> Result<(), Fault>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryArgs {
    query: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IdArgs {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyArgs {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdatePlanArgs {
    unit_id: String,
    previous_revision: u64,
    revision: u64,
    items: Vec<PlanItem>,
    #[serde(default)]
    checked_result_ids: Vec<String>,
}

pub fn task_declarations(task: Task) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "search_code",
            "description": "Search pinned repository code",
            "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"], "additionalProperties": false}
        }),
        json!({
            "name": "read_range",
            "description": "Read an issued source range handle",
            "parameters": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": false}
        }),
        json!({
            "name": "graph_neighbors",
            "description": "Inspect graph neighbors for an issued handle",
            "parameters": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"], "additionalProperties": false}
        }),
        json!({
            "name": "update_plan",
            "description": "Update unit dependency plan",
            "parameters": {"type": "object", "required": ["unitId", "previousRevision", "revision", "items"], "additionalProperties": false}
        }),
        json!({
            "name": "submit",
            "description": "End exploration and submit bounded output",
            "parameters": {"type": "object", "properties": {}, "additionalProperties": false}
        }),
    ];
    if task == Task::Document {
        tools.push(json!({
            "name": "search_kb",
            "description": "Search pinned knowledge base documents",
            "parameters": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"], "additionalProperties": false}
        }));
    }
    if task == Task::Patch {
        tools.push(json!({
            "name": "propose_edit",
            "description": "Propose an exact source edit",
            "parameters": {"type": "object", "additionalProperties": true}
        }));
    }
    tools
}

pub fn decode_tool_action(name: &str, args: &Fields) -> Result<Action, Fault> {
    let value = Value::Object(args.clone());
    match name {
        "search_code" => {
            let parsed: QueryArgs = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
            Ok(Action::SearchCode(parsed.query))
        }
        "search_kb" => {
            let parsed: QueryArgs = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
            Ok(Action::SearchKb(parsed.query))
        }
        "read_range" => {
            let parsed: IdArgs = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
            Ok(Action::ReadRange(parsed.id))
        }
        "graph_neighbors" => {
            let parsed: IdArgs = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
            Ok(Action::GraphNeighbors(parsed.id))
        }
        "update_plan" => Ok(Action::UpdatePlan(value)),
        "propose_edit" => Ok(Action::ProposeEdit(value)),
        "submit" => {
            let _: EmptyArgs = serde_json::from_value(value).map_err(|_| Fault::Invalid)?;
            Ok(Action::Submit)
        }
        _ => Err(Fault::Denied),
    }
}

pub async fn run_unit<H: ProductHost>(
    engine: &mut Engine,
    host: &mut H,
    context: AgentContext,
    prompts: Vec<Message>,
    plan: Option<&mut Plan>,
    budget: Option<Budget>,
    cancel: CancellationToken,
) -> Result<RunOutcome, Fault> {
    let declarations = task_declarations(engine.grant().task());
    let mut adapter = ProductAdapter {
        engine,
        host,
        plan,
        budget,
        cancel,
        declarations,
        events: Vec::new(),
        last_fault: None,
        clock_ms: 0,
    };
    let loop_result = run_agent_loop(&mut adapter, context, prompts).await;
    let state = adapter.engine.state();
    let explore_calls = adapter.engine.explore_calls();
    let tool_calls = adapter.engine.tool_calls();
    if let Some(fault) = adapter.last_fault {
        return Err(fault);
    }
    let messages = loop_result.map_err(|_| {
        if state == State::Cancelled {
            Fault::Cancelled
        } else if state == State::Uncertain {
            Fault::Transport
        } else {
            Fault::Protocol
        }
    })?;
    Ok(RunOutcome {
        state,
        events: adapter.events,
        messages,
        explore_calls,
        tool_calls,
    })
}

struct ProductAdapter<'a, H: ProductHost> {
    engine: &'a mut Engine,
    host: &'a mut H,
    plan: Option<&'a mut Plan>,
    budget: Option<Budget>,
    cancel: CancellationToken,
    declarations: Vec<Value>,
    events: Vec<AgentEvent>,
    last_fault: Option<Fault>,
    clock_ms: u64,
}

impl<H: ProductHost> ProductAdapter<'_, H> {
    fn fail(&mut self, fault: Fault) -> String {
        let msg = format!("{fault:?}");
        if self.last_fault.is_none() {
            self.last_fault = Some(fault);
        }
        msg
    }
}

impl<H: ProductHost> Tools for ProductAdapter<'_, H> {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
        self.events.push(event);
        Ok(())
    }

    fn has_tool(&self, name: &str) -> bool {
        self.declarations.iter().any(|tool| tool["name"] == name)
    }

    fn canonical_tool_name(&self, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        (!self.has_tool(name) && self.has_tool(&lower)).then_some(lower)
    }

    fn monotonic_ms(&mut self) -> f64 {
        self.clock_ms += 1;
        self.clock_ms as f64
    }

    fn timestamp_ms(&mut self) -> u64 {
        self.clock_ms
    }

    fn is_aborted(&self) -> bool {
        self.cancel.is_cancelled() || self.engine.state() == State::Cancelled
    }

    fn validate_arguments(&mut self, prepared: &ToolCall) -> Result<Fields, String> {
        decode_tool_action(&prepared.name, &prepared.arguments).map_err(|f| format!("{f:?}"))?;
        Ok(prepared.arguments.clone())
    }

    async fn before_tool_call(
        &mut self,
        _assistant: &Message,
        _context: &AgentContext,
        tool_call: &ToolCall,
        args: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        if args != &tool_call.arguments {
            self.last_fault = Some(Fault::Denied);
            return Ok(Some(ToolBlock {
                reason: Some("mutated arguments denied".into()),
                terminate: true,
            }));
        }
        let action = match decode_tool_action(&tool_call.name, args) {
            Ok(action) => action,
            Err(fault) => {
                self.last_fault = Some(fault.clone());
                return Ok(Some(ToolBlock {
                    reason: Some(format!("{fault:?}")),
                    terminate: true,
                }));
            }
        };
        if let Err(fault) = self.engine.step(Input::Action(action)) {
            self.last_fault = Some(fault.clone());
            return Ok(Some(ToolBlock {
                reason: Some(format!("{fault:?}")),
                terminate: true,
            }));
        }
        Ok(None)
    }

    async fn execute(
        &mut self,
        tool_call: &ToolCall,
        args: &Fields,
        _on_progress: &mut dyn FnMut(&mut Self, Value),
    ) -> Result<AgentToolResult, String> {
        if self.cancel.is_cancelled() {
            let _ = self.engine.step(Input::Cancel);
            return Err(self.fail(Fault::Cancelled));
        }
        let action = decode_tool_action(&tool_call.name, args).map_err(|f| self.fail(f))?;
        match action {
            Action::Submit => {
                let packed = match self
                    .host
                    .request_worker_context(self.engine.evidence(), self.cancel.clone())
                    .await
                {
                    Ok(packed) => packed,
                    Err(fault) => {
                        if fault == Fault::Cancelled {
                            let _ = self.engine.step(Input::Cancel);
                        }
                        return Err(self.fail(fault));
                    }
                };
                if let Some(budget) = &self.budget
                    && let Err(fault) = self.engine.check_budget(budget, &packed)
                {
                    return Err(self.fail(fault));
                }
                self.engine.step(Input::Context).map_err(|f| self.fail(f))?;

                let candidate = match self
                    .host
                    .generate_candidate(&packed, self.cancel.clone())
                    .await
                {
                    Ok(bytes) => bytes,
                    Err(fault) => {
                        if fault == Fault::Cancelled {
                            let _ = self.engine.step(Input::Cancel);
                        } else {
                            let _ = self.engine.step(Input::Uncertain);
                        }
                        return Err(self.fail(fault));
                    }
                };
                self.engine
                    .step(Input::Generated)
                    .map_err(|f| self.fail(f))?;

                if let Err(fault) = self
                    .host
                    .submit_candidate(candidate, self.cancel.clone())
                    .await
                {
                    if fault == Fault::Cancelled {
                        let _ = self.engine.step(Input::Cancel);
                    } else {
                        let _ = self.engine.step(Input::Uncertain);
                    }
                    return Err(self.fail(fault));
                }
                self.engine.step(Input::Receipt).map_err(|f| self.fail(f))?;

                Ok(AgentToolResult {
                    content: vec![Block::Text {
                        text: "submitted".into(),
                        metadata: Fields::new(),
                    }],
                    details: json!({"settled": true}),
                    terminate: Some(true),
                    metadata: Fields::new(),
                })
            }
            Action::UpdatePlan(ref value) => {
                let parsed: UpdatePlanArgs =
                    serde_json::from_value(value.clone()).map_err(|_| self.fail(Fault::Invalid))?;
                if let Some(plan) = self.plan.as_deref_mut()
                    && let Err(fault) = plan.accept(
                        &parsed.unit_id,
                        parsed.previous_revision,
                        parsed.revision,
                        parsed.items,
                        &parsed.checked_result_ids,
                    )
                {
                    return Err(self.fail(fault));
                }
                let result = self
                    .host
                    .execute_action(&tool_call.id, &action, self.cancel.clone())
                    .await
                    .map_err(|f| {
                        if f == Fault::Cancelled {
                            let _ = self.engine.step(Input::Cancel);
                        }
                        self.fail(f)
                    })?;
                self.engine
                    .step(Input::Result(result.evidence_ids))
                    .map_err(|f| self.fail(f))?;
                Ok(AgentToolResult {
                    content: result.content,
                    details: result.details,
                    terminate: None,
                    metadata: Fields::new(),
                })
            }
            other => {
                let result = self
                    .host
                    .execute_action(&tool_call.id, &other, self.cancel.clone())
                    .await
                    .map_err(|f| {
                        if f == Fault::Cancelled {
                            let _ = self.engine.step(Input::Cancel);
                        }
                        self.fail(f)
                    })?;
                self.engine
                    .step(Input::Result(result.evidence_ids))
                    .map_err(|f| self.fail(f))?;
                Ok(AgentToolResult {
                    content: result.content,
                    details: result.details,
                    terminate: None,
                    metadata: Fields::new(),
                })
            }
        }
    }
}

impl<H: ProductHost> Agent for ProductAdapter<'_, H> {
    fn declarations(&self) -> &[Value] {
        &self.declarations
    }

    async fn prepare_request(&mut self, _context: &mut AgentContext) -> Result<(), String> {
        if self.cancel.is_cancelled() {
            let _ = self.engine.step(Input::Cancel);
            return Err(self.fail(Fault::Cancelled));
        }
        self.engine.step(Input::Explore).map_err(|f| self.fail(f))?;
        Ok(())
    }

    async fn stream(
        &mut self,
        messages: Vec<Message>,
    ) -> Result<EventStream<Value, Message>, String> {
        let request = ModelRequest {
            messages,
            explore_call: self.engine.explore_calls(),
        };
        match self.host.stream_model(request, self.cancel.clone()).await {
            Ok(stream) => Ok(stream),
            Err(Fault::Cancelled) => {
                let _ = self.engine.step(Input::Cancel);
                Err(self.fail(Fault::Cancelled))
            }
            Err(fault) => {
                let _ = self.engine.step(Input::Uncertain);
                Err(self.fail(fault))
            }
        }
    }

    async fn finish_turn(
        &mut self,
        _context: &AgentContext,
        _assistant: &Message,
        _tools: &[Message],
    ) -> Result<Decision, String> {
        if self.cancel.is_cancelled() && self.engine.state() != State::Cancelled {
            let _ = self.engine.step(Input::Cancel);
            if self.last_fault.is_none() {
                self.last_fault = Some(Fault::Cancelled);
            }
            return Ok(Decision::End);
        }
        if self.last_fault.is_some()
            || matches!(
                self.engine.state(),
                State::Exploring | State::Settled | State::Cancelled | State::Uncertain
            )
        {
            return Ok(Decision::End);
        }
        Ok(Decision::Default)
    }
}
