use std::sync::Arc;

use rig_core::message::Message;
use serde::{Deserialize, Serialize};
use tanuki_protocol::TurnUsage;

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
