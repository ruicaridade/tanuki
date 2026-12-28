use sqlx::PgPool;
use tanuki_plugin::protocol::PluginEvent;

use crate::errors::Result;
use crate::events::{
    Event, SlackAppUninstalled, SlackChannelRestricted, SlackMessageReceived, SlackReactionChanged,
    SlackUninstallReason, actor, mentioned_users, message_key, moment,
};
use crate::files::read_attachments;
use crate::models::App;
use crate::queries;
use crate::wire::Callback;

const CONVERSATION_SUBTYPES: [&str; 2] = ["thread_broadcast", "file_share"];
const RESTRICTED: &str = "channel_convert_to_private";

pub struct Intake<'a> {
    pub db: &'a PgPool,
}

impl Intake<'_> {
    pub async fn read(&self, app_id: &str, callback: Callback) -> Result<Option<PluginEvent>> {
        let sent_by = |app: &App| {
            !app.awaits_deletion() && callback.api_app_id == app_id && callback.team_id == app.team_id
        };
        let Some(app) = queries::find_app_by_app_id(self.db, app_id).await?.filter(sent_by) else {
            return Ok(None);
        };

        match &*callback.event.kind {
            "message" if callback.event.subtype.as_deref() == Some(RESTRICTED) => restricted(callback),
            "message" => self.read_message(&app, callback).await,
            "reaction_added" => self.read_reaction(callback, true).await,
            "reaction_removed" => self.read_reaction(callback, false).await,
            "app_uninstalled" => uninstalled(&app, callback, SlackUninstallReason::AppUninstalled),
            "tokens_revoked" if revokes_bot(&app, &callback) => {
                uninstalled(&app, callback, SlackUninstallReason::TokensRevoked)
            }
            _ => Ok(None),
        }
    }

    async fn read_message(&self, receiver: &App, callback: Callback) -> Result<Option<PluginEvent>> {
        let Callback { team_id, event: body, .. } = callback;
        let (Some(ts), Some(channel_id), Some(receiver)) = (body.ts, body.channel, &receiver.bot_user_id)
        else {
            return Ok(None);
        };

        if body.subtype.is_some_and(|subtype| !CONVERSATION_SUBTYPES.contains(&&*subtype)) {
            return Ok(None);
        }

        let author = match &body.user {
            Some(user_id) => queries::find_app_by_bot_user(self.db, &team_id, user_id).await?,
            None => None,
        };
        let key = message_key(SlackMessageReceived::NAME, &team_id, &channel_id, &ts);
        let mut message = SlackMessageReceived {
            author_is_bot: body.bot_id.is_some() || author.is_some(),
            posted_by_bot_id: author.as_ref().map(|author| author.bot_id),
            direct_to_user_id: None,
            mentioned_user_ids: mentioned_users(&body.text),
            is_thread_reply: body.thread_ts.as_ref().is_some_and(|root| *root != ts),
            files: read_attachments(&ts, body.files),
            team_id,
            channel_id,
            channel_type: body.channel_type,
            ts,
            thread_ts: body.thread_ts,
            user_id: body.user,
            text: body.text,
        };
        message.direct_to_user_id = message.is_direct().then(|| receiver.clone());

        Ok(Some(PluginEvent {
            key: Some(key),
            conversation: Some(message.conversation()),
            ..message.event()?
        }))
    }

    async fn read_reaction(&self, callback: Callback, added: bool) -> Result<Option<PluginEvent>> {
        let Callback { api_app_id, team_id, event_id, event: body } = callback;
        let (Some(item), Some(user_id), Some(emoji), Some(moment)) =
            (body.item, body.user, body.reaction, body.event_ts.as_deref().and_then(moment))
        else {
            return Ok(None);
        };
        let ("message", Some(channel_id), Some(ts)) = (&*item.kind, &item.channel, &item.ts) else {
            return Ok(None);
        };

        let reply = queries::find_reply_target(self.db, &api_app_id, channel_id, ts, &user_id).await?;

        let Some(reply) = reply else {
            return Ok(None);
        };

        let changed = SlackReactionChanged {
            bot_id: reply.bot_id,
            request_id: reply.request_id,
            actor_id: actor(&team_id, &user_id),
            emoji,
            added,
        };
        let key = Some(format!("{}:{team_id}:{event_id}", SlackReactionChanged::NAME));
        Ok(Some(PluginEvent { key, occurred_at: Some(moment), ..changed.event()? }))
    }
}

fn revokes_bot(app: &App, callback: &Callback) -> bool {
    let revoked = callback.event.tokens.as_ref();
    revoked.zip(app.bot_user_id.as_ref()).is_some_and(|(tokens, user_id)| tokens.bot.contains(user_id))
}

fn restricted(callback: Callback) -> Result<Option<PluginEvent>> {
    let Callback { team_id, event, .. } = callback;
    let (Some(channel_id), Some(ts)) = (event.channel, event.ts) else {
        return Ok(None);
    };

    let key = Some(message_key(SlackChannelRestricted::NAME, &team_id, &channel_id, &ts));
    let restricted = SlackChannelRestricted { team_id, channel_id };
    Ok(Some(PluginEvent { key, ..restricted.event()? }))
}

fn uninstalled(app: &App, callback: Callback, reason: SlackUninstallReason) -> Result<Option<PluginEvent>> {
    let Callback { api_app_id, team_id, event_id, .. } = callback;
    let key = Some(format!("{}:{team_id}:{event_id}", SlackAppUninstalled::NAME));
    let uninstalled = SlackAppUninstalled { bot_id: app.bot_id, team_id, app_id: api_app_id, reason };
    Ok(Some(PluginEvent { key, ..uninstalled.event()? }))
}
