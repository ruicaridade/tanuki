use std::time::Duration;

use serde::Serialize;
use tanuki::prelude::*;
use tanuki::services::{WorkspaceError, WorkspaceFiles};
use tanuki::tracing::warn;
use tokio::time::{Instant, timeout_at};

use crate::api::{SlackApi, Upload};
use crate::errors::{SlackApiError, SlackError};
use crate::events::{SlackAttachment, SlackFileShared, SlackMessageReceived};
use crate::files::{self, FILE_LIMIT, base_name};
use crate::installations::{Installation, Installations};
use crate::schema::{SlackFileCreate, SlackFileSharedDetail};

const ATTACHMENT_TIMEOUT: Duration = Duration::from_secs(90);
const HIDDEN_FILE: &str = "Slack wouldn't share the file's details";
const NO_LINK: &str = "Slack didn't include a download link";
const DOWNLOAD_FAILED: &str = "Slack wouldn't hand the file over";
const WRITE_FAILED: &str = "it couldn't be written to your workspace";
const TOO_SLOW: &str = "saving it took too long";

#[derive(Serialize)]
pub struct Unsaved {
    pub number: usize,
    pub reason: String,
}

#[derive(Service)]
pub struct Transfers {
    api: Dep<SlackApi>,
    installations: Dep<Installations>,
    events: EventSink,
}

impl Transfers {
    pub async fn save(
        &self,
        bot: &Bot,
        message: &SlackMessageReceived,
        workspace: &dyn WorkspaceFiles,
    ) -> Result<Vec<Unsaved>> {
        let mut unsaved = Vec::new();
        let mut pending = files::pending(&message.files).peekable();

        if pending.peek().is_none() {
            return Ok(unsaved);
        }

        let installed = self.installations.require(bot.id, &message.team_id).await?;
        let deadline = Instant::now() + ATTACHMENT_TIMEOUT;

        for (number, attachment) in pending {
            let saved = timeout_at(deadline, self.save_attachment(&installed, attachment, workspace)).await;

            if let Some(reason) = saved.unwrap_or_else(|_| Ok(Some(TOO_SLOW.to_owned())))? {
                warn!(file_id = attachment.file_id, reason, "slack attachment not saved");
                unsaved.push(Unsaved { number, reason });
            }
        }

        Ok(unsaved)
    }

    pub async fn share(
        &self,
        bot: &Bot,
        origin: Option<&Occurrence>,
        workspace: &dyn WorkspaceFiles,
        file: SlackFileCreate,
    ) -> Result<SlackFileSharedDetail> {
        let origin = origin.and_then(Occurrence::on::<SlackMessageReceived>).ok_or(SlackError::Target {
            reason: "files can only be shared in the Slack conversation you're answering",
        })?;
        let place = origin.place(bot.id);
        let installed = self.installations.require(bot.id, &place.team_id).await?;

        let content = workspace.read(&file.path, FILE_LIMIT as usize).await?;
        let name = base_name(&file.path);
        let upload = Upload {
            name,
            title: file.title.as_deref().unwrap_or(name),
            content: &content,
            comment: file.text.as_deref(),
            alt_text: None,
        };
        let file_id = self.api.upload_file(&installed.token, &place, upload).await.map_err(explain)?;

        let shared = SlackFileShared { place, file_id, name: name.to_owned(), size: content.len() };
        self.events.emit(shared.clone()).await?;

        Ok(SlackFileSharedDetail {
            file_id: shared.file_id,
            name: shared.name,
            size: shared.size,
            channel_id: shared.place.channel_id,
            thread_ts: shared.place.thread_ts,
        })
    }

    async fn save_attachment(
        &self,
        installed: &Installation,
        attachment: &SlackAttachment,
        workspace: &dyn WorkspaceFiles,
    ) -> Result<Option<String>> {
        let (mut url, mut path) = (attachment.url.clone(), attachment.path.clone());

        if attachment.lookup {
            let Ok(file) = self.api.read_file(&installed.token, &attachment.file_id).await else {
                return Ok(Some(HIDDEN_FILE.to_owned()));
            };

            if let Some(reason) = file.skip_reason() {
                return Ok(Some(reason));
            }

            url = file.download_url().map(str::to_owned);
            path = path.map(|folder| format!("{folder}/{}", file.safe_name()));
        }

        let (Some(url), Some(path)) = (url, path) else {
            return Ok(Some(NO_LINK.to_owned()));
        };

        let content = match self.api.download_file(&installed.token, &url).await {
            Ok(content) => content,
            Err(error) => {
                warn!(file_id = attachment.file_id, %error, "slack download failed");
                return Ok(Some(DOWNLOAD_FAILED.to_owned()));
            }
        };

        match workspace.write(&path, content.into()).await {
            Err(error) if matches!(error.find(), Some(WorkspaceError::File { .. })) => {
                Ok(Some(WRITE_FAILED.to_owned()))
            }
            written => written.map(|()| None),
        }
    }
}

fn explain(error: SlackApiError) -> SlackError {
    SlackError::File {
        reason: match error {
            SlackApiError::Unconfirmed { reason } => {
                format!("{reason}; check the conversation before sending it again, since it may still appear")
            }
            refused => format!("Slack refused the upload: {refused}"),
        },
    }
}
