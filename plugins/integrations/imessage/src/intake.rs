use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;

use crate::accounts::digest;
use crate::errors::MessageError;
use crate::events::{ImessageLinkRequested, ImessageReceived, ImessageStrangerWrote, Place};
use crate::queries;
use crate::signature::Signature;
use crate::wire::{Delivery, Message};

const RECEIVED: &str = "message.received";
const DIRECT: &str = "direct";
const STRANGER_INTERVAL: i64 = 60;

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9a-f]{32}\b").expect("a valid pattern"));

#[derive(Deserialize)]
pub struct Recipient {
    pub bot: Uuid,
}

#[derive(Service)]
pub struct Intake {
    db: Db,
    seal: Dep<SecretSeal>,
}

impl Intake {
    pub async fn read(&self, bot_id: Uuid, signature: &Signature, body: &[u8]) -> Result<Option<Occurrence>> {
        let connected = queries::find_bot(&self.db, bot_id).await?.ok_or(MessageError::Unverified)?;
        let secret = connected.secret_sealed.ok_or(MessageError::Unverified)?;

        if !signature.covers(&self.seal.open(&secret)?, body) {
            return Err(MessageError::Unverified.into());
        }

        let delivery: Delivery = serde_json::from_slice(body)?;

        if delivery.kind != RECEIVED {
            return Ok(None);
        }

        self.receive(bot_id, serde_json::from_value(delivery.data.object)?).await
    }

    async fn receive(&self, bot_id: Uuid, message: Message) -> Result<Option<Occurrence>> {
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
            return Ok(Some(ImessageStrangerWrote { place }.keyed(key).into_occurrence()));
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
        Ok(Some(received.keyed(key).into_occurrence()))
    }

    async fn find_link(&self, place: &Place, handle: &str, text: &str) -> Result<Option<Occurrence>> {
        let Some(digest) = CODE.find(text).map(|code| digest(code.as_str())) else {
            return Ok(None);
        };
        if !queries::exists_link(&self.db, &digest, utc_now()).await? {
            return Ok(None);
        }

        let key = format!("{}:{digest}", ImessageLinkRequested::NAME);
        let request = ImessageLinkRequested { place: place.clone(), handle: handle.to_owned(), digest };
        Ok(Some(request.keyed(key).into_occurrence()))
    }
}
