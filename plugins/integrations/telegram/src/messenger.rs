use std::time::Duration;

use tanuki::prelude::*;
use tanuki::services::Bots;
use tanuki::tracing::warn;

use crate::api::TelegramApi;
use crate::connector::Connector;
use crate::events::{Place, TelegramMessagePosted, TelegramMessageReceived, TelegramTypingExpired};

const THINKING_REFRESH: Duration = Duration::from_secs(25);
const ADMINS: &str = "a Tanuki admin";

#[derive(Service)]
#[service(dyn Replies<TelegramMessageReceived>)]
pub struct Messenger {
    api: Dep<TelegramApi>,
    connector: Dep<Connector>,
    bots: Dep<dyn Bots>,
    context: Dep<Context>,
    events: EventSink,
}

#[async_trait]
impl Replies<TelegramMessageReceived> for Messenger {
    async fn post_reply(&self, turn: &On<BotTurnCompleted>, origin: &On<TelegramMessageReceived>) -> Result {
        if turn.silent {
            return Ok(());
        }

        self.post(origin.place(), origin.answered_message(), &turn.text).await
    }

    async fn post_notice(
        &self,
        notice: &On<BotNoticeRequested>,
        origin: &On<TelegramMessageReceived>,
    ) -> Result {
        self.post(origin.place(), origin.answered_message(), &notice.text).await
    }

    async fn mark_hop_limit(
        &self,
        _turn: &On<BotTurnSkipped>,
        origin: &On<TelegramMessageReceived>,
    ) -> Result {
        let text = "I stopped, because bots kept answering each other.";
        self.post(origin.place(), origin.answered_message(), text).await
    }

    async fn refuse_access(
        &self,
        turn: &On<BotTurnSkipped>,
        origin: &On<TelegramMessageReceived>,
    ) -> Result<bool> {
        let Some(bot) = self.bots.find(turn.bot_id()).await? else {
            return Ok(false);
        };

        if turn.turn.initiator_user_id.is_none() {
            self.explain_linking(origin.place(), origin.answered_message()).await?;
            return Ok(true);
        }

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };
        let text = if origin.direct {
            format!("You don't have access to {name} yet. Ask {owners} to share it with you.")
        } else {
            format!("You don't have access to {name} yet. Send me a private message to see who can share it.")
        };

        self.post(origin.place(), origin.answered_message(), &text).await?;
        Ok(true)
    }
}

impl Messenger {
    pub async fn post(&self, place: Place, reply_to: Option<i64>, text: &str) -> Result {
        let token = self.connector.require_token(place.bot_id).await?;
        let message_id = self.api.send(&token, &place, reply_to, text).await?;
        self.events.emit(TelegramMessagePosted { place, message_id }).await?;
        Ok(())
    }

    pub async fn explain_linking(&self, place: Place, reply_to: Option<i64>) -> Result {
        let address = self.context.settings.public_url.as_ref();
        let address = address.map(|url| format!(" at {url}")).unwrap_or_default();
        let text = format!(
            "I only answer people I know. Sign in to Tanuki{address} and link this account on the Telegram page."
        );
        self.post(place, reply_to, &text).await
    }

    pub async fn show_typing(&self, typing: TelegramTypingExpired, direct: bool) -> Result {
        let token = self.connector.require_token(typing.place.bot_id).await?;

        let shown = if direct {
            self.api.show_thinking(&token, &typing.place, typing.message_id).await
        } else {
            self.api.show_typing(&token, &typing.place).await
        };

        match shown {
            Ok(()) if direct => {
                self.events.emit_after(THINKING_REFRESH, typing).await?;
            }
            Ok(()) => (),
            Err(error) => warn!(%error, "telegram typing failed"),
        }

        Ok(())
    }
}
