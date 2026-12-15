use std::fmt;

use serde::de::{Error as _, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use time::OffsetDateTime;

pub const MAX_FRAME_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub run_id: String,
    pub allocation_id: String,
    pub generation: u64,
    pub job_id: String,
    pub epoch: u64,
}

impl Binding {
    pub(crate) fn validate(&self) -> Result<(), Fault> {
        if self.run_id.is_empty()
            || self.allocation_id.is_empty()
            || self.job_id.is_empty()
            || self.generation == 0
            || self.epoch == 0
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    Wiki,
    Document,
    Patch,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Action {
    SearchKb(String),
    SearchCode(String),
    ReadRange(String),
    GraphNeighbors(String),
    UpdatePlan(Value),
    ProposeEdit(Value),
    Submit,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    SearchKb,
    SearchCode,
    ReadRange,
    GraphNeighbors,
    UpdatePlan,
    ProposeEdit,
    Submit,
}

impl Action {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::SearchKb(_) => ActionKind::SearchKb,
            Self::SearchCode(_) => ActionKind::SearchCode,
            Self::ReadRange(_) => ActionKind::ReadRange,
            Self::GraphNeighbors(_) => ActionKind::GraphNeighbors,
            Self::UpdatePlan(_) => ActionKind::UpdatePlan,
            Self::ProposeEdit(_) => ActionKind::ProposeEdit,
            Self::Submit => ActionKind::Submit,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    Invalid,
    Denied,
    Limit,
    Stale,
    Repeated,
    Protocol,
    Cancelled,
    Transport,
    Overflow,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Frame {
    pub v: u8,
    #[serde(rename = "type")]
    pub kind: String,
    pub allocation_id: String,
    pub generation: u64,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub run_id: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub job_id: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub epoch: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub seq: Option<u64>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub request_id: Option<String>,
    #[serde(deserialize_with = "unique_json")]
    pub payload: Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Init {
    pub task: Task,
    pub scope_key: String,
    pub manifest_id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub deadline: OffsetDateTime,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reset {
    reset_id: String,
    job_id: String,
    epoch: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ack {
    #[serde(rename = "through")]
    _through: u64,
}

impl Frame {
    pub fn binding(&self) -> Result<Binding, Fault> {
        let binding = Binding {
            run_id: self.run_id.clone().ok_or(Fault::Invalid)?,
            allocation_id: self.allocation_id.clone(),
            generation: self.generation,
            job_id: self.job_id.clone().ok_or(Fault::Invalid)?,
            epoch: self.epoch.ok_or(Fault::Invalid)?,
        };
        binding.validate()?;
        Ok(binding)
    }

    pub fn init(&self, now: OffsetDateTime) -> Result<Init, Fault> {
        if self.kind != "init" {
            return Err(Fault::Invalid);
        }
        self.validate_header()?;
        self.validate_job()?;
        let init = self.parse_init()?;
        if now >= init.deadline {
            return Err(Fault::Stale);
        }
        Ok(init)
    }

    fn parse_init(&self) -> Result<Init, Fault> {
        let init = Init::deserialize(&self.payload).map_err(|_| Fault::Invalid)?;
        if self.seq != Some(1)
            || init.scope_key.len() != 64
            || !init
                .scope_key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || init.manifest_id.is_empty()
        {
            return Err(Fault::Invalid);
        }
        Ok(init)
    }

    fn validate_header(&self) -> Result<(), Fault> {
        if self.v != 1
            || self.allocation_id.is_empty()
            || self.generation == 0
            || !self.payload.is_object()
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn validate_control(&self) -> Result<(), Fault> {
        if self.run_id.is_some()
            || self.job_id.is_some()
            || self.epoch.is_some()
            || self.seq.is_some()
            || self.request_id.is_some()
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn validate_job(&self) -> Result<(), Fault> {
        self.binding()?;
        if !self.seq.is_some_and(|seq| seq > 0)
            || self.request_id.as_deref().is_none_or(str::is_empty)
        {
            return Err(Fault::Invalid);
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), Fault> {
        self.validate_header()?;
        match self.kind.as_str() {
            "hello" | "heartbeat" | "shutdown" => self.validate_control(),
            "reset" | "reset_done" => {
                self.validate_control()?;
                let reset = Reset::deserialize(&self.payload).map_err(|_| Fault::Invalid)?;
                if reset.reset_id.is_empty() || reset.job_id.is_empty() || reset.epoch == 0 {
                    return Err(Fault::Invalid);
                }
                Ok(())
            }
            "init" => {
                self.validate_job()?;
                self.parse_init()?;
                Ok(())
            }
            "ready" => {
                self.validate_job()?;
                if self.seq != Some(1) {
                    return Err(Fault::Invalid);
                }
                Ok(())
            }
            "ack" => {
                self.validate_job()?;
                Ack::deserialize(&self.payload).map_err(|_| Fault::Invalid)?;
                Ok(())
            }
            // Tool and transfer payloads are checked after live binding verification.
            "action" | "result" | "progress" | "submit" | "abort" => self.validate_job(),
            _ => Err(Fault::Invalid),
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Frame, Fault> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(Fault::Limit);
    }
    let frame: Frame = serde_json::from_slice(bytes).map_err(|_| Fault::Invalid)?;
    frame.validate()?;
    Ok(frame)
}

fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

// serde_json::Value otherwise keeps the last value of duplicate object keys.
fn unique_json<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Value, D::Error> {
    UniqueJson::deserialize(deserializer).map(|parsed| parsed.0)
}

struct UniqueJson(Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(JsonVisitor).map(Self)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value with unique object keys")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut sequence: S) -> Result<Value, S::Error> {
        let mut items = Vec::new();
        while let Some(UniqueJson(item)) = sequence.next_element()? {
            items.push(item);
        }
        Ok(Value::Array(items))
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Value, M::Error> {
        let mut items = Map::new();
        while let Some((key, UniqueJson(value))) = map.next_entry::<String, UniqueJson>()? {
            if items.insert(key, value).is_some() {
                return Err(M::Error::custom("duplicate JSON key"));
            }
        }
        Ok(Value::Object(items))
    }
}
