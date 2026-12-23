use tanuki::prelude::*;
use tanuki::services::{Access, Bots};

use crate::apps::Apps;
use crate::errors::SlackError;
use crate::events::{
    Place, SlackAvatarPreviewRequested, SlackMessageReceived, SlackMessageRequested, SlackReply,
};
use crate::installations::Installations;
use crate::schema::{
    SlackAppDetail, SlackAvatarPreview, SlackAvatarPreviewCreate, SlackBotAppCreate, SlackFileCreate,
    SlackFileSharedDetail, SlackMessageCreate, SlackMessageQueued,
};
use crate::transfers::Transfers;
use crate::workspaces::Workspaces;

pub const SEND_MESSAGE: &str = "send_slack_message";

pub struct SlackTool {
    transfers: Dep<Transfers>,
}

#[tools("slack")]
impl SlackTool {
    pub fn new(transfers: Dep<Transfers>) -> Self {
        Self { transfers }
    }

    #[tool(
        "Post a message to a Slack channel or thread you're subscribed to. Your reply already goes where the \
        message you're answering came from, so use this only to post somewhere else.",
        scope = Connected,
        external_write = false
    )]
    async fn send_slack_message(
        &self,
        context: &ToolContext,
        draft: SlackMessageCreate,
    ) -> Result<SlackMessageQueued> {
        let hops = context.origin.as_ref().map_or(0, |origin| origin.envelope.hops + 1);
        let requested = draft.request(context.bot.id, context.speaker_user_id());

        context.events.emit(requested.draft().hops(hops)).await?;
        Ok(SlackMessageQueued {
            team_id: draft.team_id,
            channel_id: draft.channel_id,
            thread_ts: draft.thread_ts,
        })
    }

    #[tool(
        "Share a file from your workspace in the Slack conversation you're answering, in the same thread, \
        for people to download. Give its path in your workspace, and optionally a title and a message to \
        post with it. Files over 25 MB can't be shared.",
        scope = Origin,
        requires_workspace
    )]
    async fn send_slack_file(
        &self,
        context: &ToolContext,
        upload: SlackFileCreate,
    ) -> Result<SlackFileSharedDetail> {
        self.transfers.share(&context.bot, context.origin.as_ref(), context.files()?, upload).await
    }
}

#[derive(Service)]
pub struct SlackAppTool {
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    workspaces: Dep<Workspaces>,
    apps: Dep<Apps>,
    installations: Dep<Installations>,
}

#[tools("slack", grant = BotBuilder, external_write = false)]
impl SlackAppTool {
    #[tool(
        "Create a bot's own Slack app, or return the one it already has, in a workspace Tanuki has \
        been granted. Leave team_id out to use the workspace this conversation is in. Creating takes a \
        moment: while the result's status is pending, the install link is posted into this conversation \
        once it's ready, for a Slack admin to open within 30 minutes. Until it's installed the bot can't \
        read or post in Slack."
    )]
    async fn connect_slack_app(
        &self,
        context: &ToolContext,
        request: SlackBotAppCreate,
    ) -> Result<SlackAppDetail> {
        let bot = self.bots.get(&request.bot).await?;

        for user_id in context.participants.all() {
            self.access.require(&bot, user_id, BotAccessLevel::Edit).await?;
        }

        let origin = context.origin.as_ref();
        let team_id = self.workspaces.choose_team(request.team_id.map(Into::into), origin).await?;
        let reply = asked_from(context)
            .map(|place| SlackReply { place, initiator_user_id: context.speaker_user_id() });

        self.apps.connect(&bot, &team_id, reply).await
    }

    #[tool(
        "Draw an avatar from preset parts and post the picture into this Slack conversation, under the \
        bot's display name. Nothing is saved until create_bot or update_bot gets the avatar.",
        scope = Origin
    )]
    async fn preview_avatar(
        &self,
        context: &ToolContext,
        preview: SlackAvatarPreviewCreate,
    ) -> Result<SlackAvatarPreview> {
        let place = asked_from(context).ok_or(SlackError::Target {
            reason: "avatar previews can only be shown in a Slack conversation",
        })?;
        let shown =
            SlackAvatarPreview { channel_id: place.channel_id.clone(), thread_ts: place.thread_ts.clone() };

        self.installations.require(place.bot_id, &place.team_id).await?;

        let title = preview.display_name.into();
        context.events.emit(SlackAvatarPreviewRequested { place, title, avatar: preview.avatar }).await?;
        Ok(shown)
    }
}

impl SlackMessageCreate {
    pub fn request(&self, bot_id: Uuid, initiator_user_id: Option<Uuid>) -> SlackMessageRequested {
        SlackMessageRequested {
            place: Place {
                bot_id,
                team_id: self.team_id.to_string(),
                channel_id: self.channel_id.to_string(),
                thread_ts: self.thread_ts.as_ref().map(ToString::to_string),
            },
            text: self.text.to_string(),
            initiator_user_id,
        }
    }
}

fn asked_from(context: &ToolContext) -> Option<Place> {
    let origin = context.origin.as_ref()?.on::<SlackMessageReceived>()?;
    Some(origin.place(context.bot.id))
}
