use chrono::{TimeDelta, Utc};
use tracing::warn;

use crate::desk::Desk;
use crate::errors::{Result, SlackApiError};
use crate::installations::{Installation, Installations};
use crate::queries;

const RECHECK_AFTER: TimeDelta = TimeDelta::hours(1);
const RETRY_AFTER: TimeDelta = TimeDelta::minutes(5);

pub struct Members<'a> {
    pub desk: &'a Desk,
}

impl Members<'_> {
    pub async fn find_confirmed_email(&self, team_id: &str, user_id: &str) -> Result<Option<String>> {
        let Some(reader) = Installations { desk: self.desk }.find_any(team_id).await? else {
            return Ok(None);
        };

        match self.ask(&reader, team_id, user_id).await {
            Ok(email) => {
                self.remember(team_id, user_id, email.is_some(), RECHECK_AFTER).await?;
                Ok(email)
            }
            Err(error @ SlackApiError::Refused { .. }) => {
                warn!(%error, "slack member lookup failed");
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn is_confirmed(&self, team_id: &str, user_id: &str) -> Result<bool> {
        let known = queries::find_member(&self.desk.db, team_id, user_id).await?;

        if let Some(member) = known.as_ref().filter(|member| member.recheck_at > Utc::now()) {
            return Ok(member.confirmed);
        }

        let Some(reader) = Installations { desk: self.desk }.find_any(team_id).await? else {
            return Ok(false);
        };

        let (confirmed, recheck_after) = match (self.ask(&reader, team_id, user_id).await, known) {
            (Ok(email), _) => (email.is_some(), RECHECK_AFTER),
            (Err(error), Some(member)) => {
                warn!(%error, "slack member recheck failed");
                (member.confirmed, RETRY_AFTER)
            }
            (Err(error @ SlackApiError::Refused { .. }), None) => {
                warn!(%error, "slack member lookup failed");
                return Ok(false);
            }
            (Err(error), None) => return Err(error.into()),
        };

        self.remember(team_id, user_id, confirmed, recheck_after).await?;
        Ok(confirmed)
    }

    async fn ask(
        &self,
        reader: &Installation,
        team_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, SlackApiError> {
        let member = self.desk.api.find_member(&reader.token, user_id).await?;
        Ok(member.and_then(|member| member.confirmed_email(team_id)))
    }

    async fn remember(
        &self,
        team_id: &str,
        user_id: &str,
        confirmed: bool,
        recheck_after: TimeDelta,
    ) -> Result {
        let recheck_at = Utc::now() + recheck_after;
        queries::update_member(&self.desk.db, team_id, user_id, confirmed, recheck_at).await
    }
}
