use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tanuki_plugin::Core;
use tanuki_plugin::protocol::{PluginEvent, WebRequest};
use url::form_urlencoded;
use uuid::Uuid;

use crate::accounts::digest;
use crate::connector::find_token;
use crate::errors::{Result, TelegramError};
use crate::events::{
    Event, Place, QuotedMessage, TelegramLinkRequested, TelegramMessageReceived, TelegramStrangerWrote,
};
use crate::models::ConnectedBot;
use crate::queries;
use crate::web::read_body;
use crate::wire::{ChatKind, Message, Sender, Update, one_line};

const SECRET_HEADER: &str = "x-telegram-bot-api-secret-token";
const BODY_LIMIT: usize = 512 * 1024;
const QUOTE_LIMIT: usize = 4_000;
const STRANGER_INTERVAL: i64 = 60;

pub struct Intake {
    pub db: PgPool,
    pub core: Core,
}

impl Intake {
    pub async fn read(&self, request: &WebRequest) -> Result<Option<PluginEvent>> {
        let bot_id = find_recipient(&request.query).ok_or(TelegramError::Unverified)?;
        let secret = find_header(request, SECRET_HEADER).ok_or(TelegramError::Unverified)?;
        let body = read_body(&request.body_base64, BODY_LIMIT)?;
        let token = find_token(&self.core, bot_id).await?.ok_or(TelegramError::Unverified)?;

        if !token.signed(secret.as_bytes()) {
            return Err(TelegramError::Unverified);
        }

        let connected = queries::find_bot(&self.db, bot_id).await?.ok_or(TelegramError::Unverified)?;
        let update: Update = serde_json::from_slice(&body)?;

        match update.message {
            Some(message) => self.receive(&connected, message).await,
            None => Ok(None),
        }
    }

    async fn receive(&self, connected: &ConnectedBot, message: Message) -> Result<Option<PluginEvent>> {
        let (Some(telegram_id), Some(username)) = (connected.telegram_id, &connected.username) else {
            return Err(TelegramError::Unverified);
        };
        let Some(sender) = message.from.as_ref().filter(|sender| !sender.is_bot) else {
            return Ok(None);
        };

        let direct = message.chat.kind == ChatKind::Private;
        let place = Place {
            bot_id: connected.bot_id,
            chat_id: message.chat.id,
            topic_id: message.message_thread_id.filter(|_| message.is_topic_message),
        };

        if let Some(request) = self.find_link(&place, sender, &message, direct).await? {
            return Ok(Some(request));
        }

        let answers_bot = message.reply_to_message.as_ref().and_then(|answered| answered.from.as_ref());
        let addressed = direct
            || answers_bot.is_some_and(|author| author.id == telegram_id)
            || message.mentions(telegram_id, username);

        if queries::find_account_owner(&self.db, sender.id).await?.is_none() {
            return addressed.then(|| warn_stranger(place, sender, &message, direct)).transpose();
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
        let code = message.text.as_deref().and_then(|text| text.strip_prefix("/start "));

        let Some(digest) = code.filter(|_| direct).map(|code| digest(code.trim())) else {
            return Ok(None);
        };
        if !queries::exists_link(&self.db, &digest, Utc::now()).await? {
            return Ok(None);
        }

        let key = format!("{}:{digest}", TelegramLinkRequested::NAME);
        let request = TelegramLinkRequested {
            place: place.clone(),
            telegram_id: sender.id,
            name: sender.name(),
            digest,
        };
        Ok(Some(request.keyed(key)?))
    }
}

fn find_recipient(query: &str) -> Option<Uuid> {
    let mut recipients = form_urlencoded::parse(query.as_bytes()).filter(|(name, _)| name == "bot");
    let recipient = recipients.next()?.1.parse().ok()?;
    recipients.next().is_none().then_some(recipient)
}

fn find_header<'a>(request: &'a WebRequest, wanted: &str) -> Option<&'a str> {
    let found = request.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case(wanted));
    found.map(|(_, value)| value.as_str())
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
