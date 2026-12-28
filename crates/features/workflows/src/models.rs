use std::str::FromStr;

use chrono::{DateTime, Utc};
use sqlx::types::Json;
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::schema::parse;

use crate::schema::{Automation, SubscriptionDraft, WorkflowCreate, WorkflowGraph, WorkflowMetadata};

#[derive(Clone, Debug)]
pub struct WorkflowDefinition {
    pub subscription_id: Uuid,
    pub bot_id: Uuid,
    pub title: String,
    pub positions: [i32; 6],
    pub destination: Option<String>,
    pub graph: Option<Json<WorkflowGraph>>,
    pub draft: Option<Json<SubscriptionDraft>>,
}

impl WorkflowDefinition {
    pub fn graph(&self) -> Option<&WorkflowGraph> {
        self.graph.as_deref()
    }

    pub fn layout(&self) -> Result<WorkflowMetadata> {
        let title = read_stored(&self.title)?;
        let destination = self.destination.as_deref().map(read_stored).transpose()?;

        Ok(WorkflowMetadata { graph: self.graph().cloned(), title, positions: self.positions, destination })
    }
}

#[derive(Clone, Debug)]
pub struct WorkflowState {
    pub value: String,
    pub revision: i32,
}

#[derive(Clone, Debug)]
pub struct WorkflowRevision {
    pub id: Uuid,
    pub workflow_id: Uuid,
    pub family_id: Uuid,
    pub bot_id: Uuid,
    pub user_id: Uuid,
    pub visibility: Option<String>,
    pub conversation_keys: Vec<String>,
    pub requests: Vec<String>,
    pub plan: String,
    pub delegated: bool,
}

impl WorkflowRevision {
    pub fn goal(&self) -> String {
        self.requests.join("\n")
    }

    pub fn workflow(&self) -> Result<WorkflowCreate> {
        parse(serde_json::from_str(&self.plan)?)
    }

    pub fn automation(&self) -> Result<Automation> {
        Ok(Automation::of(&self.workflow()?))
    }
}

#[derive(Clone, Debug)]
pub struct RevisionSummary {
    pub id: Uuid,
    pub workflow_id: Uuid,
    pub user_id: Uuid,
    pub requests: Vec<String>,
    pub delegated: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct OwnedSubscription {
    pub id: Uuid,
    pub bot_id: Uuid,
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub occurred_at: DateTime<Utc>,
    pub title: Option<String>,
    pub text: String,
}

pub(crate) fn read_stored<T: FromStr<Err = String>>(text: &str) -> Result<T> {
    Ok(text.parse().map_err(Unexpected::new)?)
}
