use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::accounts::AccountKind;
use crate::activity::TurnActivity;
use crate::models::{ModelChoice, ThinkingLevel};
use crate::turns::{HarnessResult, TurnUsage};

pub const VERSION: u8 = 10;
pub const CALL_ID_META: &str = "tanuki/callId";
pub const FILE_TOOLS: [&str; 4] = ["read", "write", "edit", "shell"];

pub fn is_runtime_name(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|next| next.is_ascii_lowercase() || next.is_ascii_digit() || "_-".contains(next))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    pub version: u8,
    pub worker: Uuid,
    pub runtime: String,
    pub models: Vec<ModelChoice>,
    #[serde(default)]
    pub unlisted: bool,
    #[serde(default)]
    pub account: Option<AccountKind>,
}

impl Registration {
    pub fn offers(&self, model: &str) -> bool {
        self.unlisted || self.models.iter().any(|offered| offered.model_id == model)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    #[serde(default)]
    pub skills: BTreeMap<String, String>,
    pub version: u8,
    pub runtime: String,
    pub execution: Uuid,
    pub bot: Uuid,
    pub lease: String,
    pub tools_token: String,
    pub model: String,
    pub session: String,
    pub instructions: String,
    pub text: String,
    pub state: Value,
    #[serde(default)]
    pub resume: Value,
    #[serde(default)]
    pub thinking: Option<ThinkingLevel>,
    pub builtin_tools: BTreeSet<String>,
    pub isolated: bool,
    #[serde(default)]
    pub live: bool,
    #[serde(default)]
    pub sends_messages: bool,
    #[serde(default)]
    pub computer: bool,
    pub output_schema: Option<Value>,
    pub timeout: f64,
    pub request_limit: NonZeroU32,
}

impl fmt::Debug for Assignment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Assignment")
            .field("execution", &self.execution)
            .field("runtime", &self.runtime)
            .field("model", &self.model)
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Started,
    Ready,
    Steer,
    Request,
    UsageUpdated(TurnUsage),
    Checkpoint(Value),
    Activity(TurnActivity),
    Heartbeat,
    Failed { reason: Option<String> },
    Interrupted,
    Completed(HarnessResult),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawRuntimeEvent", into = "RawRuntimeEvent")]
pub struct RuntimeEvent {
    pub sequence: u64,
    pub progress: Progress,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRuntimeEvent {
    sequence: u64,
    kind: RawKind,
    #[serde(default)]
    usage: Option<TurnUsage>,
    #[serde(default)]
    checkpoint: Value,
    #[serde(default)]
    activity: Option<TurnActivity>,
    #[serde(default)]
    result: Option<HarnessResult>,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawKind {
    Started,
    Ready,
    Steer,
    Request,
    #[serde(rename = "usage.updated")]
    UsageUpdated,
    Checkpoint,
    Activity,
    Heartbeat,
    Failed,
    Interrupted,
    Completed,
}

#[derive(Debug, thiserror::Error)]
#[error("the event's kind doesn't match what it carries")]
pub struct RuntimeEventError;

impl TryFrom<RawRuntimeEvent> for RuntimeEvent {
    type Error = RuntimeEventError;

    fn try_from(raw: RawRuntimeEvent) -> Result<Self, Self::Error> {
        let checkpoint = (!raw.checkpoint.is_null()).then_some(raw.checkpoint);

        if raw.reason.is_some() && raw.kind != RawKind::Failed {
            return Err(RuntimeEventError);
        }

        let progress = match (raw.kind, raw.usage, checkpoint, raw.activity, raw.result) {
            (RawKind::UsageUpdated, Some(usage), None, None, None) => Progress::UsageUpdated(usage),
            (RawKind::Checkpoint, None, Some(state), None, None) => Progress::Checkpoint(state),
            (RawKind::Activity, None, None, Some(activity), None) => Progress::Activity(activity),
            (RawKind::Completed, None, None, None, Some(result)) => Progress::Completed(result),
            (RawKind::Started, None, None, None, None) => Progress::Started,
            (RawKind::Ready, None, None, None, None) => Progress::Ready,
            (RawKind::Steer, None, None, None, None) => Progress::Steer,
            (RawKind::Request, None, None, None, None) => Progress::Request,
            (RawKind::Heartbeat, None, None, None, None) => Progress::Heartbeat,
            (RawKind::Failed, None, None, None, None) => Progress::Failed { reason: raw.reason },
            (RawKind::Interrupted, None, None, None, None) => Progress::Interrupted,
            _ => return Err(RuntimeEventError),
        };

        if raw.sequence == 0 {
            return Err(RuntimeEventError);
        }

        Ok(Self { sequence: raw.sequence, progress })
    }
}

impl From<RuntimeEvent> for RawRuntimeEvent {
    fn from(event: RuntimeEvent) -> Self {
        let sequence = event.sequence;
        let bare = |kind| Self {
            sequence,
            kind,
            usage: None,
            checkpoint: Value::Null,
            activity: None,
            result: None,
            reason: None,
        };

        match event.progress {
            Progress::Started => bare(RawKind::Started),
            Progress::Ready => bare(RawKind::Ready),
            Progress::Steer => bare(RawKind::Steer),
            Progress::Request => bare(RawKind::Request),
            Progress::Heartbeat => bare(RawKind::Heartbeat),
            Progress::Failed { reason } => Self { reason, ..bare(RawKind::Failed) },
            Progress::Interrupted => bare(RawKind::Interrupted),
            Progress::UsageUpdated(usage) => Self { usage: Some(usage), ..bare(RawKind::UsageUpdated) },
            Progress::Checkpoint(checkpoint) => Self { checkpoint, ..bare(RawKind::Checkpoint) },
            Progress::Activity(activity) => Self { activity: Some(activity), ..bare(RawKind::Activity) },
            Progress::Completed(result) => Self { result: Some(result), ..bare(RawKind::Completed) },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub sequence: u64,
    #[serde(default)]
    pub steering: Vec<String>,
    #[serde(default)]
    pub ended: bool,
    #[serde(default)]
    pub instructions: Option<String>,
}

impl Receipt {
    pub fn new(sequence: u64) -> Self {
        Self { sequence, steering: Vec::new(), ended: false, instructions: None }
    }
}
