use tanuki_plugin::protocol::{PluginBot, PluginContext};
use tanuki_plugin::{Refusal, Tool, ToolAnswer, ToolCall, tool};
use uuid::Uuid;

use crate::apps::Apps;
use crate::desk::Desk;
use crate::errors::{Result, SlackError};
use crate::events::{Event, SlackAvatarPreviewRequested, SlackMessageReceived, SlackReply};
use crate::installations::Installations;
use crate::schema::{SlackAvatarPreview, SlackAvatarPreviewCreate, SlackBotAppCreate, SlackConnectedApp};
use crate::workspaces::Workspaces;

pub const CONNECT_SLACK_APP: &str = "connect_slack_app";
pub const PREVIEW_AVATAR: &str = "preview_avatar";

pub fn declared() -> Vec<Tool> {
    vec![
        tool::<SlackBotAppCreate>(
            CONNECT_SLACK_APP,
            "Create a bot's own Slack app, or return the one it already has, in a workspace Tanuki has been \
            granted. Leave team_id out to use the workspace this conversation is in. Someone who can edit \
            the bot finishes it in Tanuki's dashboard, at dashboard_url: they install the app in Slack and \
            paste its token there. Never ask for a token in chat. In a Slack conversation the person who \
            asked is told once the app is ready. Until it's installed, or while needs_app_token is true, \
            the bot can't read Slack.",
        ),
        tool::<SlackAvatarPreviewCreate>(
            PREVIEW_AVATAR,
            "Draw an avatar from preset parts and post the picture into this Slack conversation, under the \
            bot's display name. Nothing is saved until create_bot or update_bot gets the avatar.",
        ),
    ]
}

pub struct SlackAppTool<'a> {
    pub desk: &'a Desk,
}

impl SlackAppTool<'_> {
    pub async fn call(&self, call: &ToolCall) -> Result<ToolAnswer> {
        match &*call.name {
            CONNECT_SLACK_APP => self.connect_slack_app(&call.context, call.read()?).await,
            PREVIEW_AVATAR => self.preview_avatar(&call.context, call.read()?).await,
            name => Err(Refusal::refused(format!("no tool is named {name:?}")).into()),
        }
    }

    async fn connect_slack_app(
        &self,
        context: &PluginContext,
        request: SlackBotAppCreate,
    ) -> Result<ToolAnswer> {
        let bot = self.find_editable_bot(&request.bot, &context.participants).await?;
        let origin = asked_from(context);
        let team_id = request.team_id.map(Into::into);
        let team_id = Workspaces { desk: self.desk }.choose_team(team_id, origin.as_ref()).await?;
        let reply =
            origin.map(|message| reply_to(&message, context.bot.id, context.speaker_user_id)).transpose()?;

        let (app, events) = Apps { desk: self.desk }.connect(bot.id, &team_id, reply).await?;
        let dashboard_url = self.desk.dashboard_url(&app.team_id);
        let connected = SlackConnectedApp { app, dashboard_url };
        Ok(ToolAnswer { events, ..ToolAnswer::new(&connected)? })
    }

    async fn preview_avatar(
        &self,
        context: &PluginContext,
        preview: SlackAvatarPreviewCreate,
    ) -> Result<ToolAnswer> {
        let origin = asked_from(context).ok_or(SlackError::Target {
            reason: "avatar previews can only be shown in a Slack conversation",
        })?;
        let place = origin.place(context.bot.id);
        let shown =
            SlackAvatarPreview { channel_id: place.channel_id.clone(), thread_ts: place.thread_ts.clone() };

        Installations { desk: self.desk }.require(place.bot_id, &place.team_id).await?;

        let title = preview.display_name.into();
        let requested = SlackAvatarPreviewRequested { place, title, avatar: preview.avatar }.event()?;
        Ok(ToolAnswer { events: vec![requested], ..ToolAnswer::new(&shown)? })
    }

    async fn find_editable_bot(&self, name: &str, participants: &[Uuid]) -> Result<PluginBot> {
        let core = &self.desk.core;
        let missing = || SlackError::BotNotFound { name: name.to_owned() };
        let bot = core.list_bots(None).await?.into_iter().find(|bot| bot.name == name).ok_or_else(missing)?;

        if participants.is_empty() || participants.contains(&Uuid::nil()) {
            return Err(missing().into());
        }

        for user_id in participants {
            if core.may_edit(bot.id, *user_id).await? {
                continue;
            }

            if !core.may_use(bot.id, *user_id).await? {
                return Err(missing().into());
            }

            let user = core.get_user(*user_id).await?.ok_or_else(missing)?;
            return Err(SlackError::BotNotEditable { email: user.email, bot: bot.name }.into());
        }

        Ok(bot)
    }
}

fn reply_to(
    message: &SlackMessageReceived,
    bot_id: Uuid,
    initiator_user_id: Option<Uuid>,
) -> Result<SlackReply, SlackError> {
    if message.is_direct() {
        return Ok(SlackReply { place: message.place(bot_id), initiator_user_id, visible_to: None });
    }

    let asker = message.user_id.clone().filter(|_| !message.author_is_bot).ok_or(SlackError::Target {
        reason: "news about a Slack app only goes to a person, and a bot asked for this one",
    })?;

    Ok(SlackReply { place: message.aside(bot_id), initiator_user_id, visible_to: Some(asker) })
}

fn asked_from(context: &PluginContext) -> Option<SlackMessageReceived> {
    SlackMessageReceived::read(context.origin.as_ref()?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn asked(channel_type: &str, author_is_bot: bool) -> SlackMessageReceived {
        let message = json!({
            "team_id": "T1", "channel_id": "C1", "channel_type": channel_type, "ts": "1.0", "thread_ts": null,
            "user_id": "U1", "author_is_bot": author_is_bot, "posted_by_bot_id": null,
            "direct_to_user_id": null, "mentioned_user_ids": [], "is_thread_reply": false, "text": "Connect",
        });
        serde_json::from_value(message).unwrap()
    }

    #[test]
    fn news_about_an_app_reaches_only_the_person_who_asked() {
        let visible = |message| reply_to(&message, Uuid::nil(), None).map(|reply| reply.visible_to).ok();

        assert_eq!(visible(asked("channel", false)), Some(Some("U1".to_owned())));
        assert_eq!(visible(asked("group", false)), Some(Some("U1".to_owned())));
        assert_eq!(visible(asked("im", false)), Some(None));
        assert_eq!(visible(asked("channel", true)), None);
    }
}
