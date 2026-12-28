use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::error::Result;
use crate::scope::Scope;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    Database,
    PluginHost,
    Plugin,
    Worker,
    Computers,
    SignIn,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Part {
    pub kind: PartKind,
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PartState {
    Working { note: Option<&'static str> },
    NotWorking { reason: &'static str, next_step: &'static str },
    NotSetUp { next_step: &'static str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PartHealth {
    #[serde(flatten)]
    pub state: PartState,
    pub since: Option<DateTime<Utc>>,
}

#[async_trait]
pub trait HealthSource: Send + Sync {
    fn part(&self) -> Part;

    async fn health(&self, scope: &Scope) -> Result<PartHealth>;
}

impl Part {
    pub fn only(kind: PartKind) -> Self {
        Self { kind, name: None }
    }

    pub fn named(kind: PartKind, name: impl Into<String>) -> Self {
        Self { kind, name: Some(name.into()) }
    }
}

impl PartHealth {
    pub fn working() -> Self {
        PartState::Working { note: None }.into()
    }

    pub fn resting(note: &'static str) -> Self {
        PartState::Working { note: Some(note) }.into()
    }

    pub fn not_working(reason: &'static str, next_step: &'static str) -> Self {
        PartState::NotWorking { reason, next_step }.into()
    }

    pub fn not_set_up(next_step: &'static str) -> Self {
        PartState::NotSetUp { next_step }.into()
    }

    pub fn since(self, since: DateTime<Utc>) -> Self {
        Self { since: Some(since), ..self }
    }
}

impl From<PartState> for PartHealth {
    fn from(state: PartState) -> Self {
        Self { state, since: None }
    }
}
