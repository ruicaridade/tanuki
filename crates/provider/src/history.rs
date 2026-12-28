use std::sync::Arc;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use tanuki_protocol::TurnUsage;
use thiserror::Error;

use crate::message::Message;
use crate::unversioned;

const VERSION: u64 = 1;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(try_from = "SavedSession")]
pub struct Session {
    pub messages: Vec<Arc<Message>>,
    pub summarized: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "SavedCheckpoint")]
pub struct Checkpoint {
    pub session: Session,
    pub earlier: usize,
    pub usage: TurnUsage,
}

#[derive(Debug, Error)]
enum HistoryError {
    #[error("it was saved in format {0}, and this worker reads formats up to {VERSION}")]
    Newer(u64),
    #[error(transparent)]
    Unreadable(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct SavedSession {
    #[serde(default)]
    version: u64,
    messages: Vec<Value>,
    #[serde(default)]
    summarized: bool,
}

#[derive(Deserialize)]
struct SavedCheckpoint {
    #[serde(default)]
    version: u64,
    session: Session,
    earlier: usize,
    usage: TurnUsage,
}

impl TryFrom<SavedSession> for Session {
    type Error = HistoryError;

    fn try_from(saved: SavedSession) -> Result<Self, HistoryError> {
        let read = match saved.version {
            0 => unversioned::message,
            VERSION => serde_json::from_value,
            newer => return Err(HistoryError::Newer(newer)),
        };
        let messages = saved.messages.into_iter().map(|message| read(message).map(Arc::new));

        Ok(Self { messages: messages.collect::<Result<_, _>>()?, summarized: saved.summarized })
    }
}

impl TryFrom<SavedCheckpoint> for Checkpoint {
    type Error = HistoryError;

    fn try_from(saved: SavedCheckpoint) -> Result<Self, HistoryError> {
        let SavedCheckpoint { version, session, earlier, usage } = saved;
        if version > VERSION {
            return Err(HistoryError::Newer(version));
        }

        Ok(Self { session, earlier, usage })
    }
}

impl Serialize for Session {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut saved = serializer.serialize_struct("Session", 3)?;
        saved.serialize_field("version", &VERSION)?;
        saved.serialize_field("messages", &self.messages)?;
        saved.serialize_field("summarized", &self.summarized)?;
        saved.end()
    }
}

impl Serialize for Checkpoint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut saved = serializer.serialize_struct("Checkpoint", 4)?;
        saved.serialize_field("version", &VERSION)?;
        saved.serialize_field("session", &self.session)?;
        saved.serialize_field("earlier", &self.earlier)?;
        saved.serialize_field("usage", &self.usage)?;
        saved.end()
    }
}
