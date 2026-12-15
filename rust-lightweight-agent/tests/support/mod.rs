use rust_lightweight_agent::agent::{events::*, tools::*, turn::*, types::*};
use serde_json::{Value, from_value, json};
use std::num::NonZeroUsize;
#[derive(Default)]
pub struct Fixture {
    input: Value,
    declarations: Vec<Value>,
    pub events: Vec<AgentEvent>,
    hooks: Vec<String>,
    executions: Vec<String>,
    requests: Vec<Vec<Message>>,
    sequence: Vec<String>,
    aborted: bool,
    finishes: usize,
    followed: bool,
}
impl Fixture {
    #[allow(dead_code)]
    pub fn with_input(input: Value) -> Self {
        Self {
            input,
            ..Default::default()
        }
    }
    fn hook(&mut self, name: &str) {
        self.hooks.push(name.into());
        self.sequence.push(format!("hook:{name}"));
    }
    fn queues(&self) -> bool {
        self.input["hooks"]["queue"] == true
    }
}

impl Tools for Fixture {
    fn emit(&mut self, event: AgentEvent) -> Result<(), String> {
        self.sequence
            .push(format!("event:{}", json!(&event)["type"].as_str().unwrap()));
        self.events.push(event);
        Ok(())
    }
    fn has_tool(&self, name: &str) -> bool {
        self.declarations.iter().any(|t| t["name"] == name)
    }
    fn monotonic_ms(&mut self) -> f64 {
        0.0
    }
    fn timestamp_ms(&mut self) -> u64 {
        0
    }
    fn is_aborted(&self) -> bool {
        self.aborted
    }
    fn validate_arguments(&mut self, call: &ToolCall) -> Result<Fields, String> {
        if !call.arguments.get("value").is_some_and(Value::is_string) {
            return Err(format!(
                "Validation failed for tool \"{}\":\n  - value: missing\n\nReceived arguments:\n{}",
                call.name,
                json!(&call.arguments)
            ));
        }
        Ok(call.arguments.clone())
    }
    async fn before_tool_call(
        &mut self,
        _: &Message,
        _: &AgentContext,
        call: &ToolCall,
        _: &Fields,
    ) -> Result<Option<ToolBlock>, String> {
        if self.input["hooks"]["beforeTool"] == "deny" {
            self.hook(&format!("beforeToolCall:{}", call.id));
            return Ok(Some(ToolBlock {
                reason: Some("Blocked by policy".into()),
                terminate: true,
            }));
        }
        Ok(None)
    }
    async fn execute(
        &mut self,
        call: &ToolCall,
        args: &Fields,
        _: &mut dyn FnMut(&mut Self, Value),
    ) -> Result<AgentToolResult, String> {
        self.sequence.push(format!("execute:{}", call.id));
        self.executions.push(call.id.clone());
        if call.name == "abort" {
            self.aborted = true;
            return Err("interrupted".into());
        }
        let value = args["value"].as_str().unwrap();
        Ok(from_value(json!({"content":[{"type":"text","text": format!("echoed: {value}")}],"details":{"value":value},
            "usage":{"input":1,"output":2,"cacheRead":3,"cacheWrite":4,"totalTokens":10,"cost":{"input":0.1,"output":0.2,"cacheRead":0.3,"cacheWrite":0.4,"total":1}}})).unwrap())
    }
    async fn after_tool_call(
        &mut self,
        _: &Message,
        _: &AgentContext,
        call: &ToolCall,
        _: &Fields,
        _: &AgentToolResult,
        _: bool,
    ) -> Result<Option<ToolResultPatch>, String> {
        if self.input["hooks"]["afterTool"].is_null() {
            return Ok(None);
        }
        self.hook(&format!("afterToolCall:{}", call.id));
        let mut patch = ToolResultPatch::default();
        if self.input["hooks"]["afterTool"] == "terminate" {
            patch.terminate = Some(true);
        } else {
            patch.usage = Some(
                json!({"input":5,"output":6,"cacheRead":7,"cacheWrite":8,"totalTokens":26,"cost":{"input":0.5,"output":0.6,"cacheRead":0.7,"cacheWrite":0.8,"total":2.6}}),
            );
        }
        Ok(Some(patch))
    }
}

fn terminal(event: &Value) -> Option<Message> {
    match event["type"].as_str()? {
        "done" => Some(from_value(event["message"].clone()).unwrap()),
        "error" => Some(from_value(event["error"].clone()).unwrap()),
        _ => None,
    }
}

impl Agent for Fixture {
    async fn prepare_request(&mut self, context: &mut AgentContext) -> Result<(), String> {
        if self.input["hooks"]["prepareRequest"] == true {
            self.hook("prepareRequest");
            context.messages.push(
                from_value(json!({"role":"user","content":"prepared","timestamp":0})).unwrap(),
            );
        }
        Ok(())
    }
    fn declarations(&self) -> &[Value] {
        &self.declarations
    }
    async fn steering(&mut self) -> Result<Vec<Message>, String> {
        if self.queues() {
            self.hook("getSteeringMessages");
        }
        Ok(vec![])
    }
    async fn follow_up(&mut self) -> Result<Vec<Message>, String> {
        if self.queues() {
            self.hook("getFollowUpMessages");
            if !self.followed {
                self.followed = true;
                return Ok(vec![
                    from_value(json!({"role":"user","content":"queued","timestamp":0})).unwrap(),
                ]);
            }
        }
        Ok(vec![])
    }
    async fn prepare_next_turn(&mut self, _: &mut AgentContext) -> Result<Vec<Message>, String> {
        if self.queues() {
            self.hook("prepareNextTurn");
        }
        Ok(vec![])
    }
    async fn transform_context(&mut self, messages: &[Message]) -> Result<Vec<Message>, String> {
        if self.input["hooks"]["transform"] == true {
            self.hook("transformContext");
            return Ok(messages[messages.len().saturating_sub(2)..].to_vec());
        }
        Ok(messages.to_vec())
    }
    async fn convert_to_llm(&mut self, messages: Vec<Message>) -> Result<Vec<Message>, String> {
        self.hook("convertToLlm");
        Ok(messages)
    }
    async fn finish_turn(
        &mut self,
        _: &AgentContext,
        _: &Message,
        _: &[Message],
    ) -> Result<Decision, String> {
        if !self.input["hooks"]["finish"].is_null() {
            self.hook("finishTurn");
            self.finishes += 1;
            match self.input["hooks"]["finish"].as_str() {
                Some("end") => return Ok(Decision::End),
                Some("continue") if self.finishes == 1 => return Ok(Decision::Continue),
                _ => (),
            }
        }
        Ok(Decision::Default)
    }
    async fn stream(
        &mut self,
        messages: Vec<Message>,
    ) -> Result<EventStream<Value, Message>, String> {
        let response = &self.input["responses"][self.requests.len()];
        self.requests.push(messages);
        self.sequence
            .push(format!("request:{}", self.requests.len()));
        if response["abort"] == true {
            self.aborted = true;
        }
        let events = response["events"]
            .as_array()
            .expect("unexpected model request");
        let (mut tx, rx) = event_stream(NonZeroUsize::new(events.len()).unwrap(), terminal);
        for event in events {
            assert!(tx.push(event.clone()).await);
        }
        Ok(rx)
    }
}

pub fn digest(input: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut s = String::new();
    for b in Sha256::digest(input) {
        write!(s, "{b:02x}").unwrap();
    }
    s
}
pub async fn assert_trace(name: &str) -> (String, String) {
    let data = std::fs::read_to_string(format!("tests/fixtures/loop_traces/{name}.jsonl")).unwrap();
    let mut lines = data
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let input = lines.next().unwrap();
    assert_eq!(
        input["sourceCommit"],
        "87b058778aeab63f9a21e2419f2758cb829127d2"
    );
    assert_eq!(input["case"], name);
    assert_eq!(input["schema"], 1);
    let expected = lines.next().unwrap();
    assert!(lines.next().is_none());
    let prompts = from_value(input["messages"].clone()).unwrap();
    let context = AgentContext {
        messages: from_value(input["contextMessages"].clone()).unwrap(),
    };
    let mut host = Fixture {
        declarations: from_value(input["toolDeclarations"].clone()).unwrap(),
        input,
        ..Default::default()
    };
    let messages = if host.input["run"] == "continue" {
        run_agent_loop_continue(&mut host, context).await
    } else {
        run_agent_loop(&mut host, context, prompts).await
    }
    .unwrap();
    let actual = json!({"type":"expected","events":host.events,"messages":messages,"hooks":host.hooks,
        "toolExecutionIds":host.executions,"requestCount":host.requests.len(),"requests":host.requests,"sequence":host.sequence});
    for key in [
        "sequence",
        "hooks",
        "toolExecutionIds",
        "requests",
        "messages",
        "events",
    ] {
        assert_eq!(actual[key], expected[key], "{name} mismatch at {key}");
    }
    assert_eq!(actual, expected, "{name}");
    (
        digest(&serde_json::to_vec(&expected).unwrap()),
        digest(&serde_json::to_vec(&actual).unwrap()),
    )
}
