use std::sync::Arc;

use rig_core::message::Message;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tanuki_protocol::TurnUsage;

use super::python_sessions;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub messages: Vec<Arc<Message>>,
    #[serde(default)]
    pub summarized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub session: Session,
    pub earlier: usize,
    pub usage: TurnUsage,
}

impl Session {
    pub fn open(state: &Value) -> Result<Self, serde_json::Error> {
        match state {
            Value::Null => Ok(Self::default()),
            Value::Array(_) => python_sessions::session(state),
            _ => Self::deserialize(state),
        }
    }
}

impl Checkpoint {
    pub fn open(saved: &Value) -> Result<Self, serde_json::Error> {
        match saved.get("messages") {
            Some(_) => python_sessions::checkpoint(saved),
            None => Self::deserialize(saved),
        }
    }
}
