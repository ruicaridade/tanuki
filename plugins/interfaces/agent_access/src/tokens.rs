use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use chrono::TimeDelta;
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::user as users;

use crate::errors::TokenError;
use crate::events::{AgentTokenCreated, AgentTokenRevoked};
use crate::models::AgentToken;
use crate::queries;
use crate::schema::{AgentTokenCreate, AgentTokenSecret};

const PREFIX: &str = "tanuki_";
const LIMIT: i64 = 20;

#[derive(Clone)]
pub struct AgentIdentity {
    pub user: User,
    pub can_approve: bool,
}

#[derive(Service)]
pub struct AgentTokens {
    db: Db,
    events: EventSink,
}

impl AgentTokens {
    pub async fn list(&self, user: &User) -> Result<Vec<AgentToken>> {
        queries::list_tokens(&self.db, user.id).await
    }

    pub async fn create(&self, user: &User, draft: AgentTokenCreate) -> Result<AgentTokenSecret> {
        if queries::count_tokens(&self.db, user.id).await? >= LIMIT {
            return Err(TokenError::TooMany { limit: LIMIT }.into());
        }

        let secret = format!("{PREFIX}{}", BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>()));
        let created_at = utc_now();
        let token = AgentToken {
            id: Uuid::now_v7(),
            user_id: user.id,
            name: draft.name.to_string(),
            can_approve: draft.can_approve,
            created_at,
            expires_at: created_at + TimeDelta::days(draft.days.into()),
        };
        queries::create_token(&self.db, &token, &digest(&secret)).await?;

        let AgentToken { id, name, can_approve, expires_at, .. } = token;
        let created = AgentTokenCreated { user_id: user.id, token_id: id, name, can_approve, expires_at };
        self.events.emit(created).await?;
        Ok(AgentTokenSecret { id, token: secret, expires_at })
    }

    pub async fn revoke(&self, user: &User, token_id: Uuid) -> Result {
        if !queries::delete_token(&self.db, user.id, token_id).await? {
            return Err(TokenError::NotFound.into());
        }

        self.events.emit(AgentTokenRevoked { user_id: user.id, token_id }).await?;
        Ok(())
    }

    pub async fn identify(&self, secret: &str) -> Result<AgentIdentity> {
        let owner = queries::find_token_owner(&self.db, &digest(secret), utc_now()).await?;
        let owner = owner.ok_or(TokenError::Refused)?;
        let user = users::find_user(&self.db, owner.user_id).await?.ok_or(TokenError::Refused)?;
        Ok(AgentIdentity { user, can_approve: owner.can_approve })
    }
}

fn digest(secret: &str) -> String {
    hex::encode(Sha256::digest(secret))
}
