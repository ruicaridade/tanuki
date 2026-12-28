use std::sync::LazyLock;

use chrono::Utc;
use regex::Regex;
use reqwest::StatusCode;
use sqlx::PgPool;
use tanuki_plugin::Core;
use tanuki_plugin::protocol::{PluginEvent, WebAnswer, WebRequest};
use url::form_urlencoded;
use uuid::Uuid;

use crate::accounts::digest;
use crate::errors::{MessageError, RequestError, Result};
use crate::events::{Event, ImessageLinkRequested, ImessageReceived, ImessageStrangerWrote, Place};
use crate::signature::Signature;
use crate::wire::{Delivery, Message};
use crate::{queries, web};

const RECEIVED: &str = "message.received";
const DIRECT: &str = "direct";
const BODY_LIMIT: usize = 512 * 1024;
const STRANGER_INTERVAL: i64 = 60;

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9a-f]{32}\b").expect("a valid pattern"));

pub struct Intake {
    pub db: PgPool,
    pub core: Core,
}

impl Intake {
    pub async fn receive(&self, request: &WebRequest) -> Result<WebAnswer> {
        let bot_id = recipient(&request.query).ok_or(MessageError::Unverified)?;
        let signature = Signature::read(&request.headers).ok_or(MessageError::Unverified)?;
        let body = web::body(request)?;

        if body.len() > BODY_LIMIT {
            return Err(RequestError::TooLarge { limit: BODY_LIMIT }.into());
        }

        let event = self.read(bot_id, &signature, &body).await?;

        Ok(WebAnswer { events: event.into_iter().collect(), ..web::empty(StatusCode::OK) })
    }

    async fn read(&self, bot_id: Uuid, signature: &Signature, body: &[u8]) -> Result<Option<PluginEvent>> {
        let connected = queries::find_bot(&self.db, bot_id).await?.ok_or(MessageError::Unverified)?;
        let secret = connected.secret_sealed.ok_or(MessageError::Unverified)?;

        if !signature.covers(&self.core.open(&secret).await?, body) {
            return Err(MessageError::Unverified.into());
        }

        let delivery: Delivery = serde_json::from_slice(body)?;

        if delivery.kind != RECEIVED {
            return Ok(None);
        }

        self.accept(bot_id, serde_json::from_value(delivery.data.object)?).await
    }

    async fn accept(&self, bot_id: Uuid, message: Message) -> Result<Option<PluginEvent>> {
        let Message { id, space, sent_by, received_by, addressed_to, content, timestamps } = message;
        let Some(line) = received_by.or(addressed_to).filter(|_| space.kind == DIRECT) else {
            return Ok(None);
        };

        let (text, attachments) = content.read();

        if text.is_empty() && attachments.is_empty() {
            return Ok(None);
        }

        let handle = sent_by.handle.to_lowercase();
        let place = Place { bot_id, space_id: space.id, line_id: line.id };

        if let Some(request) = self.find_link(&place, &handle, &text).await? {
            return Ok(Some(request));
        }

        if queries::find_account_owner(&self.db, &handle).await?.is_none() {
            let window = timestamps.received_at.timestamp() / STRANGER_INTERVAL;
            let key = format!("{}:{bot_id}:{}:{window}", ImessageStrangerWrote::NAME, place.space_id);
            return Ok(Some(ImessageStrangerWrote { place }.keyed(key)));
        }

        let key = format!("{}:{bot_id}:{id}", ImessageReceived::NAME);
        let received = ImessageReceived {
            bot_id,
            space_id: place.space_id,
            line_id: place.line_id,
            message_id: id,
            sent_at: timestamps.received_at,
            handle,
            text,
            attachments,
        };
        Ok(Some(PluginEvent { conversation: Some(received.conversation()), ..received.keyed(key) }))
    }

    async fn find_link(&self, place: &Place, handle: &str, text: &str) -> Result<Option<PluginEvent>> {
        let Some(digest) = CODE.find(text).map(|code| digest(code.as_str())) else {
            return Ok(None);
        };
        if !queries::exists_link(&self.db, &digest, Utc::now()).await? {
            return Ok(None);
        }

        let key = format!("{}:{digest}", ImessageLinkRequested::NAME);
        let request = ImessageLinkRequested { place: place.clone(), handle: handle.to_owned(), digest };
        Ok(Some(request.keyed(key)))
    }
}

fn recipient(query: &str) -> Option<Uuid> {
    let bot = form_urlencoded::parse(query.as_bytes()).find(|(name, _)| name == "bot");
    bot.and_then(|(_, bot)| bot.parse().ok())
}
