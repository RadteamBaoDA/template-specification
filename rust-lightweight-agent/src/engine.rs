//! Pure unit state machine and bounded action guard (no network or filesystem I/O).

use std::collections::BTreeSet;

use serde_json::Value;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;

use crate::{
    context::{Budget, PackedContext},
    policy::Grant,
    wire::{Action, Binding, Fault},
};

pub const MAX_EXPLORE_CALLS: u32 = 12;
pub const MAX_TOOL_CALLS: u32 = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Ready,
    Exploring,
    AwaitingResult,
    AwaitingContext,
    Generating,
    Submitting,
    Settled,
    Cancelled,
    Uncertain,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Input {
    Explore,
    Action(Action),
    Result(Vec<String>),
    Context,
    Generated,
    Receipt,
    Uncertain,
    Cancel,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    Explore,
    Execute(Action),
    Continue,
    RequestContext,
    Generate,
    Submit,
    Settled,
    Abort,
}

#[derive(Debug)]
pub struct Engine {
    grant: Grant,
    state: State,
    explore_calls: u32,
    tool_calls: u32,
    evidence: BTreeSet<String>,
    seen_actions: BTreeSet<(String, Vec<u8>)>,
}

impl Engine {
    pub fn new(grant: Grant) -> Result<Self, Fault> {
        grant.binding().validate()?;
        Ok(Self {
            grant,
            state: State::Ready,
            explore_calls: 0,
            tool_calls: 0,
            evidence: BTreeSet::new(),
            seen_actions: BTreeSet::new(),
        })
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn binding(&self) -> &Binding {
        self.grant.binding()
    }

    pub fn grant(&self) -> &Grant {
        &self.grant
    }

    pub fn grant_mut(&mut self) -> &mut Grant {
        &mut self.grant
    }

    pub fn explore_calls(&self) -> u32 {
        self.explore_calls
    }

    pub fn tool_calls(&self) -> u32 {
        self.tool_calls
    }

    pub fn evidence(&self) -> &BTreeSet<String> {
        &self.evidence
    }

    pub fn charge_tool(&mut self) -> Result<(), Fault> {
        if self.tool_calls >= MAX_TOOL_CALLS {
            return Err(Fault::Limit);
        }
        self.tool_calls += 1;
        Ok(())
    }

    pub fn check_budget(&self, budget: &Budget, packed: &PackedContext) -> Result<(), Fault> {
        budget.validate(packed)
    }

    pub fn step(&mut self, input: Input) -> Result<Effect, Fault> {
        if matches!(input, Input::Cancel) {
            self.state = State::Cancelled;
            return Ok(Effect::Abort);
        }
        match self.state {
            State::Cancelled => return Err(Fault::Cancelled),
            State::Uncertain => return Err(Fault::Stale),
            _ => {}
        }
        if matches!(input, Input::Uncertain) {
            return match self.state {
                State::Exploring
                | State::AwaitingResult
                | State::AwaitingContext
                | State::Generating
                | State::Submitting => {
                    self.state = State::Uncertain;
                    Err(Fault::Transport)
                }
                _ => Err(Fault::Protocol),
            };
        }

        match (self.state, input) {
            (State::Ready, Input::Explore) => {
                if self.explore_calls >= MAX_EXPLORE_CALLS {
                    return Err(Fault::Limit);
                }
                self.explore_calls += 1;
                self.state = State::Exploring;
                Ok(Effect::Explore)
            }
            (State::Exploring, Input::Action(action)) => {
                self.grant
                    .authorize(self.grant.binding(), &action, OffsetDateTime::now_utc())?;
                if matches!(action, Action::Submit) {
                    self.state = State::AwaitingContext;
                    return Ok(Effect::RequestContext);
                }
                let fingerprint = (normalize_action(&action), self.evidence_digest());
                if self.seen_actions.contains(&fingerprint) {
                    return Err(Fault::Repeated);
                }
                self.charge_tool()?;
                self.seen_actions.insert(fingerprint);
                self.state = State::AwaitingResult;
                Ok(Effect::Execute(action))
            }
            (State::AwaitingResult, Input::Result(ids)) => {
                for id in ids {
                    if !id.is_empty() {
                        self.grant.issue_evidence(id.clone())?;
                        self.evidence.insert(id);
                    }
                }
                self.state = State::Ready;
                Ok(Effect::Continue)
            }
            (State::AwaitingContext, Input::Context) => {
                self.state = State::Generating;
                Ok(Effect::Generate)
            }
            (State::Generating, Input::Generated) => {
                self.state = State::Submitting;
                Ok(Effect::Submit)
            }
            (State::Submitting, Input::Receipt) => {
                self.state = State::Settled;
                Ok(Effect::Settled)
            }
            _ => Err(Fault::Protocol),
        }
    }

    fn evidence_digest(&self) -> Vec<u8> {
        let mut hasher = Sha256::new();
        for id in &self.evidence {
            hasher.update((id.len() as u64).to_le_bytes());
            hasher.update(id.as_bytes());
        }
        hasher.finalize().to_vec()
    }
}

fn normalize_action(action: &Action) -> String {
    match action {
        Action::SearchKb(query) => format!("search_kb:{}", collapse_whitespace(query)),
        Action::SearchCode(query) => format!("search_code:{}", collapse_whitespace(query)),
        Action::ReadRange(id) => format!("read_range:{id}"),
        Action::GraphNeighbors(id) => format!("graph_neighbors:{id}"),
        Action::UpdatePlan(value) => format!("update_plan:{}", canonical_json(value)),
        Action::ProposeEdit(value) => format!("propose_edit:{}", canonical_json(value)),
        Action::Submit => "submit".to_owned(),
    }
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn canonical_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}
