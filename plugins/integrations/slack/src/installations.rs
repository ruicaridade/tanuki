use slack_morphism::{SlackApiToken, SlackApiTokenValue};
use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;

use crate::errors::SlackError;
use crate::models::App;
use crate::queries;

pub struct Installation {
    pub bot_id: Uuid,
    pub app_id: Option<String>,
    pub bot_user_id: Option<String>,
    pub token: SlackApiToken,
}

#[derive(Service)]
pub struct Installations {
    db: Db,
    seal: Dep<SecretSeal>,
}

impl Installations {
    pub async fn find(&self, bot_id: Uuid, team_id: &str) -> Result<Option<Installation>> {
        self.open(queries::find_bot_app(&self.db, bot_id, team_id).await?)
    }

    pub async fn require(&self, bot_id: Uuid, team_id: &str) -> Result<Installation> {
        let missing = || SlackError::AppMissing { team_id: team_id.to_owned() };
        Ok(self.find(bot_id, team_id).await?.ok_or_else(missing)?)
    }

    pub async fn find_any(&self, team_id: &str) -> Result<Option<Installation>> {
        self.open(queries::find_installed_app(&self.db, team_id).await?)
    }

    fn open(&self, app: Option<App>) -> Result<Option<Installation>> {
        let Some((sealed, app)) = app.and_then(|mut app| Some((app.bot_token_sealed.take()?, app))) else {
            return Ok(None);
        };

        Ok(Some(Installation {
            bot_id: app.bot_id,
            app_id: app.app_id,
            bot_user_id: app.bot_user_id,
            token: SlackApiToken::new(SlackApiTokenValue(self.seal.open(&sealed)?)),
        }))
    }
}
