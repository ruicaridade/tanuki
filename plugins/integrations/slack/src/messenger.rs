use std::time::Duration;

use tanuki::avatars;
use tanuki::prelude::*;
use tanuki::tracing::warn;

use crate::api::{SlackApi, Upload};
use crate::events::{
    Place, SlackAvatarPreviewRequested, SlackMessagePosted, SlackTypingExpired, message_key,
};
use crate::installations::Installations;
use crate::models::TurnMessage;
use crate::queries;

const TYPING_STATUS: &str = "is typing...";
const TYPING_REFRESH: Duration = Duration::from_secs(90);
const PREVIEW_SIZE: u32 = 512;

#[derive(Service)]
pub struct Messenger {
    db: Db,
    api: Dep<SlackApi>,
    installations: Dep<Installations>,
    events: EventSink,
}

impl Messenger {
    pub async fn post_message(
        &self,
        place: Place,
        text: &str,
        initiator_user_id: Option<Uuid>,
        reply_to_request_id: Option<Uuid>,
    ) -> Result {
        let installed = self.installations.require(place.bot_id, &place.team_id).await?;
        let ts = self.api.post_message(&installed.token, &place, text).await?;
        let message = TurnMessage {
            team_id: &place.team_id,
            channel_id: &place.channel_id,
            ts: &ts,
            bot_id: place.bot_id,
            initiator_user_id,
            reply_to_request_id,
        };

        queries::create_turn_message(&self.db, &message).await?;

        let key = message_key(SlackMessagePosted::NAME, &place.team_id, &place.channel_id, &ts);
        self.events.emit(SlackMessagePosted { place, ts }.keyed(key)).await?;
        Ok(())
    }

    pub async fn post_ephemeral(&self, place: &Place, user_id: &str, text: &str) -> Result<bool> {
        let Some(installed) = self.installations.find(place.bot_id, &place.team_id).await? else {
            return Ok(false);
        };

        self.api.post_ephemeral(&installed.token, place, user_id, text).await?;
        Ok(true)
    }

    pub async fn add_reaction(&self, place: &Place, ts: &str, name: &str) -> Result {
        let Some(installed) = self.installations.find(place.bot_id, &place.team_id).await? else {
            return Ok(());
        };

        if let Err(error) = self.api.add_reaction(&installed.token, &place.channel_id, ts, name).await {
            warn!(app_id = installed.app_id, %error, "slack reaction failed");
        }

        Ok(())
    }

    pub async fn show_typing(&self, typing: SlackTypingExpired) -> Result {
        if self.set_status(&typing.place, TYPING_STATUS).await? {
            self.events.emit_after(TYPING_REFRESH, typing).await?;
        }

        Ok(())
    }

    pub async fn clear_typing(&self, place: &Place) -> Result {
        self.set_status(place, "").await?;
        Ok(())
    }

    pub async fn post_preview(&self, preview: &SlackAvatarPreviewRequested) -> Result {
        let place = &preview.place;

        let Some(installed) = self.installations.find(place.bot_id, &place.team_id).await? else {
            return Ok(());
        };

        let upload = Upload {
            name: "avatar.png",
            title: &preview.title,
            content: &avatars::render(&preview.avatar, PREVIEW_SIZE).await?,
            comment: None,
            alt_text: Some(&preview.title),
        };

        self.api.upload_file(&installed.token, place, upload).await?;
        Ok(())
    }

    async fn set_status(&self, place: &Place, status: &str) -> Result<bool> {
        let Some(thread_ts) = &place.thread_ts else {
            return Ok(false);
        };
        let Some(installed) = self.installations.find(place.bot_id, &place.team_id).await? else {
            return Ok(false);
        };

        let shown = self.api.set_status(&installed.token, &place.channel_id, thread_ts, status).await;

        if let Err(error) = &shown {
            warn!(app_id = installed.app_id, %error, "slack status failed");
        }

        Ok(shown.is_ok())
    }
}
