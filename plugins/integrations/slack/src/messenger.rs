use std::time::Duration;

use slack_morphism::api::SlackApiFilesComplete;
use tanuki::avatars;
use tanuki::prelude::*;
use tanuki::services::MessageFiles;
use tanuki::tracing::warn;

use crate::api::{SlackApi, Upload};
use crate::events::{
    Place, SlackAvatarPreviewRequested, SlackFileShared, SlackMessagePosted, SlackTypingExpired, message_key,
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
    files: Dep<dyn MessageFiles>,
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

    pub async fn post_bot_message(
        &self,
        place: Place,
        message: &BotMessageRequested,
        reply_to_request_id: Option<Uuid>,
    ) -> Result {
        if message.files.is_empty() {
            let speaker = message.speaker_user_id;
            return self.post_message(place, &message.text, speaker, reply_to_request_id).await;
        }

        let installed = self.installations.require(place.bot_id, &place.team_id).await?;
        let mut uploaded = Vec::new();

        for file in &message.files {
            let content = self.files.read(file).await?;
            let upload = Upload { name: &file.name, content: &content, alt_text: None };
            uploaded.push(self.api.upload_file(&installed.token, upload).await?);
        }

        let sharing = uploaded
            .iter()
            .zip(&message.files)
            .map(|(id, file)| SlackApiFilesComplete::new(id.clone().into()).with_title(file.name.clone()))
            .collect();
        let comment = Some(&*message.text).filter(|text| !text.is_empty());
        self.api.share_files(&installed.token, &place, sharing, comment).await?;

        for (file_id, file) in uploaded.into_iter().zip(&message.files) {
            let shared = SlackFileShared {
                place: place.clone(),
                file_id,
                name: file.name.clone(),
                size: file.size as usize,
            };
            self.events.emit(shared).await?;
        }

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

    pub async fn resume_typing(&self, place: &Place, request_id: Option<Uuid>) -> Result {
        let ended = match request_id {
            Some(request_id) => self.events.exists_caused(request_id, &TURN_OUTCOMES).await?,
            None => true,
        };

        if !ended {
            self.set_status(place, TYPING_STATUS).await?;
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
            content: &avatars::render(&preview.avatar, PREVIEW_SIZE).await?,
            alt_text: Some(&preview.title),
        };

        let file_id = self.api.upload_file(&installed.token, upload).await?;
        let picture = SlackApiFilesComplete::new(file_id.into()).with_title(preview.title.clone());
        self.api.share_files(&installed.token, place, vec![picture], None).await?;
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
