use std::time::Duration;

use slack_morphism::api::SlackApiFilesComplete;
use tanuki_plugin::protocol::PluginEvent;
use tracing::warn;
use uuid::Uuid;

use crate::api::Upload;
use crate::desk::Desk;
use crate::errors::{Failure, Result};
use crate::events::{
    Event, Place, SlackAvatarPreviewRequested, SlackFileShared, SlackMessagePosted, SlackTypingExpired,
};
use crate::installations::{Installation, Installations};
use crate::models::TurnMessage;
use crate::queries;
use crate::turns::MessageRequested;

const TYPING_STATUS: &str = "is typing...";
const TYPING_REFRESH: Duration = Duration::from_secs(90);
const PREVIEW_SIZE: u32 = 512;

pub struct Messenger<'a> {
    pub desk: &'a Desk,
}

impl Messenger<'_> {
    pub async fn post_message(
        &self,
        place: Place,
        text: &str,
        initiator_user_id: Option<Uuid>,
        reply_to_request_id: Option<Uuid>,
    ) -> Result<PluginEvent> {
        let installed = self.require(&place).await?;
        let ts = self.desk.api.post_message(&installed.token, &place, text).await?;
        let message = TurnMessage {
            team_id: &place.team_id,
            channel_id: &place.channel_id,
            ts: &ts,
            bot_id: place.bot_id,
            initiator_user_id,
            reply_to_request_id,
        };

        queries::create_turn_message(&self.desk.db, &message).await?;
        SlackMessagePosted { place, ts }.receipt()
    }

    pub async fn post_bot_message(
        &self,
        place: Place,
        message: &MessageRequested,
        reply_to_request_id: Option<Uuid>,
    ) -> Result<Vec<PluginEvent>> {
        if message.files.is_empty() {
            let speaker = message.speaker_user_id;
            let posted = self.post_message(place, &message.text, speaker, reply_to_request_id).await?;
            return Ok(vec![posted]);
        }

        let installed = self.require(&place).await?;
        let mut uploaded = Vec::new();

        for file in &message.files {
            let content = self.desk.core.read_message_file(&serde_json::to_value(file)?).await;
            let content = content.map_err(|refusal| Failure::Core(refusal).unwritten())?;
            let upload = Upload { name: &file.name, content: &content, alt_text: None };
            uploaded.push(self.desk.api.upload_file(&installed.token, upload).await?);
        }

        let sharing = uploaded
            .iter()
            .zip(&message.files)
            .map(|(id, file)| SlackApiFilesComplete::new(id.clone().into()).with_title(file.name.clone()))
            .collect();
        let comment = Some(&*message.text).filter(|text| !text.is_empty());
        self.desk.api.share_files(&installed.token, &place, sharing, comment).await?;

        let shared = uploaded.into_iter().zip(&message.files).map(|(file_id, file)| {
            let (place, name) = (place.clone(), file.name.clone());
            SlackFileShared { place, file_id, name, size: file.size as usize }.event()
        });
        shared.collect()
    }

    pub async fn post_ephemeral(&self, place: &Place, user_id: &str, text: &str) -> Result<bool> {
        let Some(installed) = self.find(place).await.map_err(Failure::unwritten)? else {
            return Ok(false);
        };

        self.desk.api.post_ephemeral(&installed.token, place, user_id, text).await?;
        Ok(true)
    }

    pub async fn add_reaction(&self, place: &Place, ts: &str, name: &str) -> Result {
        let Some(installed) = self.find(place).await? else {
            return Ok(());
        };

        if let Err(error) = self.desk.api.add_reaction(&installed.token, &place.channel_id, ts, name).await {
            warn!(app_id = installed.app_id, %error, "slack reaction failed");
        }

        Ok(())
    }

    pub async fn show_typing(&self, typing: SlackTypingExpired) -> Result<Vec<PluginEvent>> {
        if !self.set_status(&typing.place, TYPING_STATUS).await? {
            return Ok(Vec::new());
        }

        let delay_seconds = Some(TYPING_REFRESH.as_secs());
        Ok(vec![PluginEvent { delay_seconds, ..typing.event()? }])
    }

    pub async fn resume_typing(&self, place: &Place, request_id: Option<Uuid>) -> Result {
        let ended = match request_id {
            Some(request_id) => self.desk.has_ended(request_id).await?,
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

        let Some(installed) = self.find(place).await.map_err(Failure::unwritten)? else {
            return Ok(());
        };

        let avatar = serde_json::to_value(&preview.avatar)?;
        let image = self.desk.core.draw_avatar(&avatar, PREVIEW_SIZE).await;
        let image = image.map_err(|refusal| Failure::Core(refusal).unwritten())?;
        let upload = Upload { name: "avatar.png", content: &image, alt_text: Some(&preview.title) };

        let file_id = self.desk.api.upload_file(&installed.token, upload).await?;
        let picture = SlackApiFilesComplete::new(file_id.into()).with_title(preview.title.clone());
        self.desk.api.share_files(&installed.token, place, vec![picture], None).await?;
        Ok(())
    }

    async fn find(&self, place: &Place) -> Result<Option<Installation>> {
        Installations { desk: self.desk }.find(place.bot_id, &place.team_id).await
    }

    async fn require(&self, place: &Place) -> Result<Installation> {
        let installed = Installations { desk: self.desk }.require(place.bot_id, &place.team_id).await;
        installed.map_err(Failure::unwritten)
    }

    async fn set_status(&self, place: &Place, status: &str) -> Result<bool> {
        let Some(thread_ts) = &place.thread_ts else {
            return Ok(false);
        };
        let Some(installed) = self.find(place).await? else {
            return Ok(false);
        };

        let shown = self.desk.api.set_status(&installed.token, &place.channel_id, thread_ts, status).await;

        if let Err(error) = &shown {
            warn!(app_id = installed.app_id, %error, "slack status failed");
        }

        Ok(shown.is_ok())
    }
}
