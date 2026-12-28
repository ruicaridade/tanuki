use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki_plugin::WriteOutcome;

use crate::connection::BotToken;
use crate::errors::{Result, TelegramError};
use crate::events::Place;
use crate::text::split_message;
use crate::wire::{Answer, Me, Refused, Sent, Update};

const TIMEOUT: Duration = Duration::from_secs(30);
const LARGEST_ANSWER: usize = 8 * 1024 * 1024;
const UPDATES_AT_ONCE: u32 = 20;
const REASON: usize = 500;
const RICH_LIMIT: usize = 32_000;
const PLAIN_LIMIT: usize = 4_096;

pub struct TelegramApi {
    http: Client,
    address: String,
}

impl TelegramApi {
    pub fn new(address: impl Into<String>) -> reqwest::Result<Self> {
        let http = Client::builder().redirect(Policy::none()).build()?;
        Ok(Self { http, address: address.into() })
    }

    pub async fn get_me(&self, token: &BotToken) -> Result<Me> {
        self.call(token, "getMe", json!({})).await.map_err(TelegramError::without_writing)
    }

    pub async fn get_updates(
        &self,
        token: &BotToken,
        offset: Option<i64>,
        wait: Duration,
    ) -> Result<Vec<Update>> {
        let mut wanted =
            json!({ "timeout": wait.as_secs(), "limit": UPDATES_AT_ONCE, "allowed_updates": ["message"] });

        if let Some(offset) = offset {
            wanted["offset"] = offset.into();
        }

        let updates = self.call_within(wait + TIMEOUT, token, "getUpdates", wanted).await;
        updates.map_err(TelegramError::without_writing)
    }

    pub async fn delete_webhook(&self, token: &BotToken) -> Result {
        let deleted = self.call::<bool>(token, "deleteWebhook", json!({ "drop_pending_updates": false }));
        deleted.await.map(drop).map_err(TelegramError::without_writing)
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
            Err(TelegramError::Refused { .. }) => self.send_plain(token, place, reply_to, text).await,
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

        for part in split_message(text, PLAIN_LIMIT) {
            let reply_to = reply_to.filter(|_| last.is_none());
            let message = addressed(place, reply_to, json!({ "text": part }));

            match self.call::<Sent>(token, "sendMessage", message).await {
                Err(error) if last.is_some() => {
                    return Err(uncertain(format!("only part of a long message was sent: {error}")));
                }
                sent => last = Some(sent?.message_id),
            }
        }

        last.ok_or_else(|| TelegramError::write(WriteOutcome::Refused, "the message is empty"))
    }

    async fn call<T: DeserializeOwned>(
        &self,
        token: &BotToken,
        method: &'static str,
        body: Value,
    ) -> Result<T> {
        self.call_within(TIMEOUT, token, method, body).await
    }

    async fn call_within<T: DeserializeOwned>(
        &self,
        limit: Duration,
        token: &BotToken,
        method: &'static str,
        body: Value,
    ) -> Result<T> {
        let url = format!("{}/bot{}/{method}", self.address, token.expose());
        let sent = self.http.post(url).timeout(limit).json(&body).send().await;
        let response = sent.map_err(|error| {
            TelegramError::write(WriteOutcome::unanswered(&error), error.without_url().to_string())
        })?;
        let status = response.status();

        if !status.is_success() {
            return Err(refused(status, &read(response).await.unwrap_or_default()));
        }

        let body = read(response).await.map_err(uncertain)?;
        let answer = serde_json::from_slice::<Answer<T>>(&body);
        Ok(answer.map_err(|_| uncertain("error decoding response body".to_owned()))?.result)
    }
}

async fn read(mut response: Response) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|error| error.without_url().to_string())? {
        if body.len() + chunk.len() > LARGEST_ANSWER {
            return Err("its answer was too large".to_owned());
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn refused(status: StatusCode, body: &[u8]) -> TelegramError {
    if status == StatusCode::CONFLICT {
        return TelegramError::Conflict;
    }

    let detail: String = String::from_utf8_lossy(body).chars().take(REASON).collect();
    let reason = format!("{status} {detail}");
    let retry_after = serde_json::from_slice::<Refused>(body).ok().and_then(Refused::retry_after);

    match TelegramError::write(WriteOutcome::answered(status), reason) {
        TelegramError::Unavailable { reason, .. } => TelegramError::Unavailable { reason, retry_after },
        error => error,
    }
}

fn uncertain(reason: String) -> TelegramError {
    TelegramError::Uncertain { reason }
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
