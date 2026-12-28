use chrono::{DateTime, Utc};
use tanuki::prelude::*;

#[event("agent_access.token.created", is(PersonalEvent))]
pub struct AgentTokenCreated {
    pub user_id: Uuid,
    pub token_id: Uuid,
    pub name: String,
    pub can_approve: bool,
    pub expires_at: DateTime<Utc>,
}

#[event("agent_access.token.revoked", is(PersonalEvent))]
pub struct AgentTokenRevoked {
    pub user_id: Uuid,
    pub token_id: Uuid,
}
