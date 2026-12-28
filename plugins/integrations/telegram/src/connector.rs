use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use tanuki_plugin::protocol::PluginEvent;
use tanuki_plugin::{Core, parse};
use url::Url;
use uuid::Uuid;

use crate::api::TelegramApi;
use crate::connection::{BotToken, TelegramCredential};
use crate::errors::{Result, TelegramError};
use crate::events::{
    Event, TelegramBotConnected, TelegramBotRefused, TelegramMessageReceived, TelegramWebhookRequested,
    key_of,
};
use crate::models::ConnectedBot;
use crate::{NAME, queries};

const RELEASE_SECONDS: u64 = 5;

pub struct Connection {
    id: Uuid,
    token: BotToken,
}

pub struct Connector {
    pub db: PgPool,
    pub api: Arc<TelegramApi>,
    pub core: Core,
    pub operation_id: Uuid,
}

impl Connector {
    pub async fn request_all(&self) -> Result<Vec<PluginEvent>> {
        let connected = queries::list_bots(&self.db).await?;
        connected.into_iter().map(|connected| self.request(connected.bot_id)).collect()
    }

    pub async fn request_sharing(&self, connection_id: Uuid) -> Result<Vec<PluginEvent>> {
        self.list_sharing(&mut *self.db.acquire().await?, connection_id).await
    }

    pub async fn replace(&self, bot_id: Uuid, replaced_at: DateTime<Utc>) -> Result {
        let mut transaction = self.db.begin().await?;
        let mut events = self.release(&mut transaction, bot_id, replaced_at).await?;

        events.push(self.request(bot_id)?);
        self.core.emit(events).await?;
        Ok(transaction.commit().await?)
    }

    pub async fn forget(&self, bot_id: Uuid, forgotten_at: DateTime<Utc>) -> Result {
        let mut transaction = self.db.begin().await?;
        let events = self.release(&mut transaction, bot_id, forgotten_at).await?;

        if !events.is_empty() {
            self.core.emit(events).await?;
        }

        Ok(transaction.commit().await?)
    }

    pub async fn connect(&self, bot_id: Uuid, final_attempt: bool) -> Result {
        if self.core.find_bot(bot_id).await?.is_none() {
            return Ok(());
        }
        let Some(connection) = find_connection(&self.core, bot_id).await? else {
            return self.forget(bot_id, Utc::now()).await;
        };

        let known = queries::find_bot(&self.db, bot_id).await?;
        let mut connected = ConnectedBot {
            bot_id,
            connection_id: connection.id,
            telegram_id: None,
            username: None,
            problem: None,
        };
        let event = match self.register(bot_id, &connection.token).await {
            Ok((telegram_id, username)) => {
                (connected.telegram_id, connected.username) = (Some(telegram_id), Some(username.clone()));

                if known.is_some_and(|known| known.telegram_id == Some(telegram_id)) {
                    None
                } else {
                    self.core.ensure_subscription(bot_id, &answer_people(bot_id)).await?;
                    let event = TelegramBotConnected { bot_id, username };
                    Some(event.keyed(key_of::<TelegramBotConnected>(self.operation_id))?)
                }
            }
            Err(error) if final_attempt || cannot_work(&error) => {
                let reason = error.to_string();
                connected.problem = Some(reason.clone());

                if let Some(known) = known.filter(|_| !cannot_work(&error)) {
                    (connected.telegram_id, connected.username) = (known.telegram_id, known.username);
                }

                let event = TelegramBotRefused { bot_id, reason };
                Some(event.keyed(key_of::<TelegramBotRefused>(self.operation_id))?)
            }
            Err(error) => return Err(error),
        };

        let mut transaction = self.db.begin().await?;
        queries::update_bot(&mut *transaction, &connected, Utc::now()).await?;

        if let Some(event) = event {
            self.core.emit(vec![event]).await?;
        }

        Ok(transaction.commit().await?)
    }

    async fn register(&self, bot_id: Uuid, token: &BotToken) -> Result<(i64, String)> {
        let webhook = webhook_url(self.core.public_url(), bot_id)?;
        let me = self.api.get_me(token).await?;

        if queries::exists_other_bot(&self.db, me.id, bot_id).await? {
            return Err(TelegramError::TokenTaken);
        }

        self.api.set_webhook(token, &webhook).await?;
        Ok((me.id, me.username))
    }

    async fn release(
        &self,
        db: &mut PgConnection,
        bot_id: Uuid,
        released_at: DateTime<Utc>,
    ) -> Result<Vec<PluginEvent>> {
        let Some(connection_id) = queries::delete_bot(&mut *db, bot_id, released_at).await? else {
            return Ok(Vec::new());
        };

        let sharing = self.list_sharing(db, connection_id).await?;
        let later = |event| PluginEvent { delay_seconds: Some(RELEASE_SECONDS), ..event };
        Ok(sharing.into_iter().map(later).collect())
    }

    async fn list_sharing(&self, db: &mut PgConnection, connection_id: Uuid) -> Result<Vec<PluginEvent>> {
        let connected = queries::list_bots(db).await?;
        let sharing = connected.into_iter().filter(|connected| connected.connection_id == connection_id);
        sharing.map(|connected| self.request(connected.bot_id)).collect()
    }

    fn request(&self, bot_id: Uuid) -> Result<PluginEvent> {
        let key = format!("{}:{bot_id}", key_of::<TelegramWebhookRequested>(self.operation_id));
        TelegramWebhookRequested { bot_id }.keyed(key)
    }
}

pub async fn find_token(core: &Core, bot_id: Uuid) -> Result<Option<BotToken>> {
    Ok(find_connection(core, bot_id).await?.map(|connection| connection.token))
}

async fn find_connection(core: &Core, bot_id: Uuid) -> Result<Option<Connection>> {
    let Some(connection) = core.bot_connection(bot_id).await? else {
        return Ok(None);
    };

    let credential: TelegramCredential = parse(Value::Object(connection.credential))?;
    Ok(Some(Connection { id: connection.id, token: credential.bot_token }))
}

pub fn listens_to_itself(bot_id: Uuid, subscription: &Value) -> bool {
    let conditions = subscription["filter"]["conditions"].as_array();
    conditions.is_some_and(|conditions| conditions.contains(&own_messages(bot_id)))
}

fn cannot_work(error: &TelegramError) -> bool {
    matches!(error, TelegramError::Address | TelegramError::TokenTaken | TelegramError::Refused { .. })
}

fn own_messages(bot_id: Uuid) -> Value {
    json!({ "field": "bot_id", "operator": "equals", "value": bot_id })
}

fn answer_people(bot_id: Uuid) -> Value {
    let addressed = json!({ "field": "addressed", "operator": "equals", "value": true });

    json!({
        "event_type": TelegramMessageReceived::NAME,
        "filter": { "conditions": [own_messages(bot_id), addressed], "in_conversation": false },
        "instruction": null,
        "delivery": "origin",
        "expires_at": null,
    })
}

fn webhook_url(public_url: &str, bot_id: Uuid) -> Result<Url> {
    let public_url = Url::parse(public_url).ok().filter(|url| url.scheme() == "https");
    let public_url = public_url.ok_or(TelegramError::Address)?;
    let mut webhook = public_url.join(&format!("/events/{NAME}")).map_err(|_| TelegramError::Address)?;

    webhook.query_pairs_mut().append_pair("bot", &bot_id.to_string());
    Ok(webhook)
}
