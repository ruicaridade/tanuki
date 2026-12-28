use std::sync::Arc;

use tanuki_plugin::Core;
use tanuki_plugin::protocol::{PluginEvent, ReplyAnswer, ReplyRequest, ReplyStep};
use tracing::warn;
use url::Url;
use uuid::Uuid;

use crate::api::TelegramApi;
use crate::connection::BotToken;
use crate::connector::find_token;
use crate::errors::{Result, TelegramError};
use crate::events::{
    Event, Place, Spoken, TelegramMessagePosted, TelegramMessageReceived, TelegramTypingExpired, TurnSkipped,
    read,
};

const THINKING_REFRESH: u64 = 25;
const ADMINS: &str = "a Tanuki admin";
const HOP_LIMIT: &str = "I stopped, because bots kept answering each other.";

pub struct Messenger {
    pub api: Arc<TelegramApi>,
    pub core: Core,
}

impl Messenger {
    pub async fn reply(&self, request: &ReplyRequest) -> Result<ReplyAnswer> {
        let origin = TelegramMessageReceived::find(&request.origin)?;
        let origin = origin.ok_or(TelegramError::ReplyOrigin(request.origin.id))?;
        let (place, reply_to) = (origin.place(), origin.answered_message());

        let text = match request.step {
            ReplyStep::PostMessage | ReplyStep::PostNotice => read::<Spoken>(&request.event)?.text,
            ReplyStep::EndTurn => return Ok(ReplyAnswer::default()),
            ReplyStep::MarkHopLimit => HOP_LIMIT.to_owned(),
            ReplyStep::RefuseAccess => {
                let turn = read::<TurnSkipped>(&request.event)?;

                match self.explain_refusal(&turn, origin.direct).await? {
                    Some(text) => text,
                    None => return Ok(ReplyAnswer::default()),
                }
            }
        };

        Ok(ReplyAnswer { told: true, events: vec![self.post(place, reply_to, &text).await?] })
    }

    pub async fn post(&self, place: Place, reply_to: Option<i64>, text: &str) -> Result<PluginEvent> {
        let token = self.require_token(place.bot_id).await?;
        let message_id = self.api.send(&token, &place, reply_to, text).await?;
        TelegramMessagePosted { place, message_id }.event()
    }

    pub fn explain_linking(&self) -> String {
        let address = Url::parse(self.core.public_url()).ok();
        let address = address.map(|url| format!(" at {url}")).unwrap_or_default();
        format!(
            "I only answer people I know. Sign in to Tanuki{address} and link this account under Channels."
        )
    }

    pub async fn show_typing(
        &self,
        typing: TelegramTypingExpired,
        direct: bool,
    ) -> Result<Option<PluginEvent>> {
        let token = self.require_token(typing.place.bot_id).await?;

        if !direct {
            if let Err(error) = self.api.show_typing(&token, &typing.place).await {
                warn!(%error, "telegram typing failed");
            }

            return Ok(None);
        }

        if let Err(error) = self.api.show_thinking(&token, &typing.place, typing.message_id).await {
            warn!(%error, "telegram typing failed");
            return Ok(None);
        }

        let name = TelegramTypingExpired::NAME;
        let expired = typing.keyed(format!("{name}:{}:{}", typing.request_id, typing.refreshes))?;
        Ok(Some(PluginEvent { delay_seconds: Some(THINKING_REFRESH), ..expired }))
    }

    async fn explain_refusal(&self, turn: &TurnSkipped, direct: bool) -> Result<Option<String>> {
        let bot = self.core.find_bot(turn.bot_id).await;
        let bot = bot.map_err(|refusal| TelegramError::from(refusal).before_writing())?;
        let Some(bot) = bot else {
            return Ok(None);
        };

        if turn.initiator_user_id.is_none() {
            return Ok(Some(self.explain_linking()));
        }

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };

        Ok(Some(if direct {
            format!("You don't have access to {name} yet. Ask {owners} to share it with you.")
        } else {
            format!("You don't have access to {name} yet. Send me a private message to see who can share it.")
        }))
    }

    async fn require_token(&self, bot_id: Uuid) -> Result<BotToken> {
        let found = find_token(&self.core, bot_id).await;
        found.map_err(TelegramError::before_writing)?.ok_or(TelegramError::Disconnected)
    }
}
