use std::time::Duration;

use tanuki::prelude::*;
use tanuki::services::Bots;
use tanuki::tracing::warn;

use crate::api::PhotonApi;
use crate::connector::Connector;
use crate::events::{ImessagePosted, ImessageReceived, ImessageTypingExpired, Place};

const TYPING_REFRESH: Duration = Duration::from_secs(45);
const ADMINS: &str = "a Tanuki admin";

#[derive(Service)]
#[service(dyn Replies<ImessageReceived>)]
pub struct Messenger {
    api: Dep<PhotonApi>,
    connector: Dep<Connector>,
    bots: Dep<dyn Bots>,
    context: Dep<Context>,
    events: EventSink,
}

#[async_trait]
impl Replies<ImessageReceived> for Messenger {
    async fn post_message(&self, message: &On<BotMessageRequested>, origin: &On<ImessageReceived>) -> Result {
        self.post(origin.place(), &message.text).await
    }

    async fn end_turn(&self, _turn: &On<BotTurnCompleted>, origin: &On<ImessageReceived>) -> Result {
        self.stop_typing(&origin.place()).await
    }

    async fn post_notice(&self, notice: &On<BotNoticeRequested>, origin: &On<ImessageReceived>) -> Result {
        self.post(origin.place(), &notice.text).await
    }

    async fn mark_hop_limit(&self, _turn: &On<BotTurnSkipped>, origin: &On<ImessageReceived>) -> Result {
        let text = "I stopped, because bots kept answering each other.";
        self.post(origin.place(), text).await
    }

    async fn refuse_access(&self, turn: &On<BotTurnSkipped>, origin: &On<ImessageReceived>) -> Result<bool> {
        let Some(bot) = self.bots.find(turn.bot_id()).await? else {
            return Ok(false);
        };

        if turn.turn.initiator_user_id.is_none() {
            self.explain_linking(origin.place()).await?;
            return Ok(true);
        }

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };
        let text = format!("You don't have access to {name} yet. Ask {owners} to share it with you.");

        self.post(origin.place(), &text).await?;
        Ok(true)
    }
}

impl Messenger {
    pub async fn post(&self, place: Place, text: &str) -> Result {
        let project = self.connector.require_project(place.bot_id).await?;
        let message_id = self.api.send(&project, &place, text).await?;
        self.events.emit(ImessagePosted { place, message_id }).await?;
        Ok(())
    }

    pub async fn explain_linking(&self, place: Place) -> Result {
        let address = self.context.settings.public_url.as_ref();
        let address = address.map(|url| format!(" at {url}")).unwrap_or_default();
        let text = format!(
            "I only answer people I know. Sign in to Tanuki{address} and link this number under Channels."
        );
        self.post(place, &text).await
    }

    pub async fn show_typing(&self, typing: ImessageTypingExpired) -> Result {
        let project = self.connector.require_project(typing.place.bot_id).await?;

        match self.api.set_typing(&project, &typing.place, true).await {
            Ok(()) => {
                self.events.emit_after(TYPING_REFRESH, typing).await?;
            }
            Err(error) => warn!(%error, "imessage typing failed"),
        }

        Ok(())
    }

    async fn stop_typing(&self, place: &Place) -> Result {
        let project = self.connector.require_project(place.bot_id).await?;

        if let Err(error) = self.api.set_typing(&project, place, false).await {
            warn!(%error, "imessage typing failed");
        }

        Ok(())
    }
}
