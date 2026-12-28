use tanuki_plugin::protocol::PluginEvent;
use tracing::warn;
use url::Url;
use uuid::Uuid;

use crate::connector::{Connector, nothing_written};
use crate::errors::{MessageError, Result};
use crate::events::{AccessRefused, Event, ImessagePosted, ImessageReceived, ImessageTypingExpired, Place};

const TYPING_REFRESH_SECONDS: u64 = 45;
const TYPING_REFRESHES: u32 = 40;
const TURN_OUTCOMES: [&str; 3] = ["bot.turn.completed", "bot.turn.skipped", "bot.turn.failed"];
const ADMINS: &str = "a Tanuki admin";

pub struct Messenger {
    pub connector: Connector,
}

impl Messenger {
    pub async fn post(&self, place: Place, text: &str) -> Result<PluginEvent> {
        let project = self.connector.require_project(place.bot_id).await?;
        let message_id = self.connector.api.send(&project, &place, text).await?;
        Ok(ImessagePosted { place, message_id }.draft())
    }

    pub async fn explain_linking(&self, place: Place) -> Result<PluginEvent> {
        let address = Url::parse(self.connector.core.public_url()).ok();
        let address = address.map(|url| format!(" at {url}")).unwrap_or_default();
        let text = format!(
            "I only answer people I know. Sign in to Tanuki{address} and link this number under Channels."
        );
        self.post(place, &text).await
    }

    pub async fn explain_hop_limit(&self, place: Place) -> Result<PluginEvent> {
        self.post(place, "I stopped, because bots kept answering each other.").await
    }

    pub async fn refuse_access(&self, place: Place, turn: AccessRefused) -> Result<Option<PluginEvent>> {
        let found = self.connector.core.find_bot(turn.bot_id).await;
        let Some(bot) = found.map_err(nothing_written)? else {
            return Ok(None);
        };

        if turn.initiator_user_id.is_none() {
            return self.explain_linking(place).await.map(Some);
        }

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };
        let text = format!("You don't have access to {name} yet. Ask {owners} to share it with you.");

        self.post(place, &text).await.map(Some)
    }

    pub async fn start_typing(&self, request_id: Uuid, origin_id: Uuid) -> Result<Vec<PluginEvent>> {
        let origin = self.connector.core.get_event(origin_id).await?;
        let origin = origin.as_ref().and_then(ImessageReceived::of).ok_or(MessageError::Origin(origin_id))?;

        self.show_typing(ImessageTypingExpired { place: origin.place(), request_id, refreshes: 0 }).await
    }

    pub async fn keep_typing(&self, typing: ImessageTypingExpired) -> Result<Vec<PluginEvent>> {
        let ended = self.connector.core.caused(typing.request_id, &TURN_OUTCOMES).await?;

        if !ended.is_empty() || typing.refreshes >= TYPING_REFRESHES {
            return Ok(Vec::new());
        }

        self.show_typing(ImessageTypingExpired { refreshes: typing.refreshes + 1, ..typing }).await
    }

    async fn show_typing(&self, typing: ImessageTypingExpired) -> Result<Vec<PluginEvent>> {
        let project = self.connector.require_project(typing.place.bot_id).await?;

        if let Err(error) = self.connector.api.set_typing(&project, &typing.place, true).await {
            warn!(%error, "imessage typing failed");
            return Ok(Vec::new());
        }

        Ok(vec![PluginEvent { delay_seconds: Some(TYPING_REFRESH_SECONDS), ..typing.draft() }])
    }

    pub async fn stop_typing(&self, place: &Place) -> Result {
        let project = self.connector.require_project(place.bot_id).await?;

        if let Err(error) = self.connector.api.set_typing(&project, place, false).await {
            warn!(%error, "imessage typing failed");
        }

        Ok(())
    }
}
