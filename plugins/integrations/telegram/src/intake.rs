use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tanuki_plugin::Core;
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::accounts::digest;
use crate::errors::Result;
use crate::events::{
    Event, Place, QuotedMessage, TelegramLinkRequested, TelegramMessageReceived, TelegramStrangerWrote,
};
use crate::queries;
use crate::wire::{ChatKind, Me, Message, Sender, Update, one_line};

const QUOTE_LIMIT: usize = 4_000;
const STRANGER_INTERVAL: i64 = 60;

pub struct Intake {
    pub db: PgPool,
    pub core: Core,
    pub bot_id: Uuid,
    pub me: Me,
}

impl Intake {
    pub async fn read(&self, update: Update) -> Result<Option<PluginEvent>> {
        match update.message {
            Some(message) => self.receive(serde_json::from_value(message)?).await,
            None => Ok(None),
        }
    }

    async fn receive(&self, message: Message) -> Result<Option<PluginEvent>> {
        let Some(sender) = message.from.as_ref().filter(|sender| !sender.is_bot) else {
            return Ok(None);
        };

        let direct = message.chat.kind == ChatKind::Private;
        let place = Place {
            bot_id: self.bot_id,
            chat_id: message.chat.id,
            topic_id: message.message_thread_id.filter(|_| message.is_topic_message),
        };

        if let Some(request) = self.find_link(&place, sender, &message, direct).await? {
            return Ok(Some(request));
        }

        let answers_bot = message.reply_to_message.as_ref().and_then(|answered| answered.from.as_ref());
        let addressed = direct
            || answers_bot.is_some_and(|author| author.id == self.me.id)
            || message.mentions(self.me.id, &self.me.username);

        if queries::find_account_owner(&self.db, sender.id).await?.is_none() {
            return addressed.then(|| warn_stranger(place, sender, &message, direct)).transpose();
        }

        if self.has_used_link(&message, direct).await? {
            return Ok(None);
        }

        let attachments = message.attachments();
        let text = message.text.clone().unwrap_or_default();

        if text.is_empty() && attachments.is_empty() {
            return Ok(None);
        }

        let key = format!(
            "{}:{}:{}:{}",
            TelegramMessageReceived::NAME,
            place.bot_id,
            place.chat_id,
            message.message_id
        );
        let received = TelegramMessageReceived {
            bot_id: place.bot_id,
            chat_id: place.chat_id,
            chat_title: message.chat.title.as_deref().map(one_line),
            topic_id: place.topic_id,
            message_id: message.message_id,
            sent_at: DateTime::from_timestamp_secs(message.date).unwrap_or_else(Utc::now),
            sender_id: sender.id,
            sender_name: sender.name(),
            direct,
            addressed,
            text,
            attachments,
            quoted: message.reply_to_message.as_deref().and_then(quote),
        };
        Ok(Some(PluginEvent { conversation: Some(received.conversation()), ..received.keyed(key)? }))
    }

    async fn find_link(
        &self,
        place: &Place,
        sender: &Sender,
        message: &Message,
        direct: bool,
    ) -> Result<Option<PluginEvent>> {
        let Some(digest) = read_link(message, direct) else {
            return Ok(None);
        };
        if !queries::exists_link(&self.db, &digest, Utc::now()).await? {
            return Ok(None);
        }

        let key = key_of_link(&digest);
        let request = TelegramLinkRequested {
            place: place.clone(),
            telegram_id: sender.id,
            name: sender.name(),
            digest,
        };
        Ok(Some(request.keyed(key)?))
    }

    async fn has_used_link(&self, message: &Message, direct: bool) -> Result<bool> {
        match read_link(message, direct) {
            Some(digest) => Ok(self.core.find_event(&key_of_link(&digest)).await?.is_some()),
            None => Ok(false),
        }
    }
}

fn read_link(message: &Message, direct: bool) -> Option<String> {
    let code = message.text.as_deref()?.strip_prefix("/start ").filter(|_| direct)?;
    Some(digest(code.trim()))
}

fn key_of_link(digest: &str) -> String {
    format!("{}:{digest}", TelegramLinkRequested::NAME)
}

fn warn_stranger(place: Place, sender: &Sender, message: &Message, direct: bool) -> Result<PluginEvent> {
    let window = message.date / STRANGER_INTERVAL;
    let key = format!("{}:{}:{}:{window}", TelegramStrangerWrote::NAME, place.bot_id, sender.id);
    let reply_to = (!direct).then_some(message.message_id);
    TelegramStrangerWrote { place, reply_to }.keyed(key)
}

fn quote(message: &Message) -> Option<QuotedMessage> {
    let text: String = message.text.as_ref()?.chars().take(QUOTE_LIMIT).collect();
    let author = message.from.as_ref().map_or_else(|| "someone".to_owned(), Sender::name);
    Some(QuotedMessage { author, text })
}
