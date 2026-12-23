use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki::failures::{WriteError, WriteOutcome};
use tanuki::prelude::*;
use url::Url;

use crate::connection::BotToken;
use crate::events::Place;
use crate::wire::{Answer, Me, Sent};

const SERVICE: &str = "Telegram";
const TIMEOUT: Duration = Duration::from_secs(30);
const RICH_LIMIT: usize = 32_000;
const PLAIN_LIMIT: usize = 4_096;

pub struct TelegramApi {
    http: Client,
    address: String,
}

impl TelegramApi {
    pub fn new(address: impl Into<String>) -> Result<Self> {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build()?;
        Ok(Self { http, address: address.into() })
    }

    pub async fn get_me(&self, token: &BotToken) -> Result<Me> {
        self.call(token, "getMe", json!({})).await
    }

    pub async fn set_webhook(&self, token: &BotToken, url: &Url) -> Result {
        let webhook =
            json!({ "url": url, "secret_token": token.webhook_secret(), "allowed_updates": ["message"] });
        self.call::<bool>(token, "setWebhook", webhook).await?;
        Ok(())
    }

    pub async fn show_thinking(&self, token: &BotToken, place: &Place, draft_id: i64) -> Result {
        let draft = addressed(place, None, json!({ "draft_id": draft_id, "text": "" }));
        self.call::<bool>(token, "sendMessageDraft", draft).await?;
        Ok(())
    }

    pub async fn show_typing(&self, token: &BotToken, place: &Place) -> Result {
        let action = addressed(place, None, json!({ "action": "typing" }));
        self.call::<bool>(token, "sendChatAction", action).await?;
        Ok(())
    }

    pub async fn send(
        &self,
        token: &BotToken,
        place: &Place,
        reply_to: Option<i64>,
        text: &str,
    ) -> Result<i64> {
        if text.chars().count() > RICH_LIMIT {
            return self.send_plain(token, place, reply_to, text).await;
        }

        let message = addressed(place, reply_to, json!({ "rich_message": { "markdown": text } }));

        match self.call::<Sent>(token, "sendRichMessage", message).await {
            Err(error) if refused(&error) => self.send_plain(token, place, reply_to, text).await,
            sent => Ok(sent?.message_id),
        }
    }

    async fn send_plain(
        &self,
        token: &BotToken,
        place: &Place,
        reply_to: Option<i64>,
        text: &str,
    ) -> Result<i64> {
        let mut last = None;

        for part in split(text) {
            let reply_to = reply_to.filter(|_| last.is_none());
            let message = addressed(place, reply_to, json!({ "text": part }));

            match self.call::<Sent>(token, "sendMessage", message).await {
                Err(error) if last.is_some() => {
                    return Err(uncertain(format!("only part of a long message was sent: {error}")).into());
                }
                sent => last = Some(sent?.message_id),
            }
        }

        last.ok_or_else(|| WriteError::new(SERVICE, WriteOutcome::Refused, "the message is empty").into())
    }

    async fn call<T: DeserializeOwned>(
        &self,
        token: &BotToken,
        method: &'static str,
        body: Value,
    ) -> Result<T> {
        let url = format!("{}/bot{}/{method}", self.address, token.expose());
        let sent = self.http.post(url).json(&body).send().await;
        let answer = WriteError::check(SERVICE, sent).await?.json::<Answer<T>>().await;
        Ok(answer.map_err(|error| uncertain(error.without_url().to_string()))?.result)
    }
}

fn uncertain(reason: String) -> WriteError {
    WriteError::new(SERVICE, WriteOutcome::Uncertain, reason)
}

pub fn refused(error: &Error) -> bool {
    matches!(error.find(), Some(WriteError::Refused { .. }))
}

fn addressed(place: &Place, reply_to: Option<i64>, mut body: Value) -> Value {
    body["chat_id"] = place.chat_id.into();

    if let Some(topic_id) = place.topic_id {
        body["message_thread_id"] = topic_id.into();
    }

    if let Some(message_id) = reply_to {
        body["reply_parameters"] = json!({ "message_id": message_id, "allow_sending_without_reply": true });
    }

    body
}

fn split(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text.trim();

    while !rest.is_empty() {
        let mut units = 0;
        let fits = rest.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > PLAIN_LIMIT
        });
        let cut = fits.map_or(rest.len(), |(end, _)| {
            rest[..end].rfind('\n').or_else(|| rest[..end].rfind(' ')).filter(|cut| *cut > 0).unwrap_or(end)
        });

        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }

    parts
}
