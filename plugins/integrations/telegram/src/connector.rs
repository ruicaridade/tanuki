use std::sync::Arc;

use chrono::Utc;
use serde_json::{Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{ConnectionVersion, PluginEvent};
use tanuki_plugin::{Core, parse};
use uuid::Uuid;

use crate::api::TelegramApi;
use crate::connection::{BotToken, TelegramCredential};
use crate::errors::{Result, TelegramError};
use crate::events::{Event, TelegramBotConnected, TelegramBotRefused, TelegramMessageReceived};
use crate::models::ConnectedBot;
use crate::queries;
use crate::wire::Me;

pub struct Connected {
    pub token: BotToken,
    pub me: Me,
    bot: ConnectedBot,
}

pub struct Connector {
    pub db: PgPool,
    pub api: Arc<TelegramApi>,
    pub core: Core,
}

impl Connector {
    pub async fn connect(&self, binding: &ConnectionVersion) -> Result<Connected> {
        let bot_id = binding.bot_id;
        let token = find_token(&self.core, bot_id).await?.ok_or(TelegramError::Disconnected)?;
        let me = self.api.get_me(&token).await?;

        if queries::exists_other_bot(&self.db, me.id, bot_id).await? {
            return Err(TelegramError::TokenTaken);
        }

        let known = queries::find_bot(&self.db, bot_id).await?;
        let is_new = known.as_ref().is_none_or(|known| known.telegram_id != Some(me.id));
        let is_current = known.as_ref().is_some_and(|known| {
            known.username.as_ref() == Some(&me.username) && known.updated_at >= binding.updated_at
        });

        if is_new {
            self.core.ensure_subscription(bot_id, &answer_people(bot_id)).await?;
        }

        let bot = ConnectedBot {
            bot_id,
            connection_id: binding.connection_id,
            telegram_id: Some(me.id),
            username: Some(me.username.clone()),
            problem: known.as_ref().and_then(|known| known.problem.clone()),
            updated_at: Utc::now(),
        };

        if is_new {
            let connected = TelegramBotConnected { bot_id, username: me.username.clone() };
            self.save(&bot, Some(announce(&connected, binding, known.as_ref())?)).await?;
        } else if !is_current {
            self.save(&bot, None).await?;
        }

        Ok(Connected { token, me, bot })
    }

    pub async fn report(&self, binding: &ConnectionVersion, error: &TelegramError) -> Result {
        let bot_id = binding.bot_id;
        let reason = error.to_string();
        let known = queries::find_bot(&self.db, bot_id).await?;
        let known_problem = known.as_ref().and_then(|known| known.problem.as_ref());
        let is_news = known_problem.is_none_or(|known| error.needs_a_person() && *known != reason);

        if !is_news {
            return Ok(());
        }

        let refused = TelegramBotRefused { bot_id, reason: reason.clone() };
        let refused = announce(&refused, binding, known.as_ref())?;
        let lost_account = matches!(error, TelegramError::TokenTaken | TelegramError::Refused { .. });
        let (telegram_id, username) = known
            .filter(|_| !lost_account)
            .map(|known| (known.telegram_id, known.username))
            .unwrap_or_default();

        let bot = ConnectedBot {
            bot_id,
            connection_id: binding.connection_id,
            telegram_id,
            username,
            problem: Some(reason),
            updated_at: Utc::now(),
        };
        self.save(&bot, Some(refused)).await
    }

    pub async fn clear_problem(&self, connected: &mut Connected) -> Result {
        if connected.bot.problem.is_none() {
            return Ok(());
        }

        let bot = ConnectedBot { problem: None, updated_at: Utc::now(), ..connected.bot.clone() };
        self.save(&bot, None).await?;
        connected.bot = bot;
        Ok(())
    }

    async fn save(&self, bot: &ConnectedBot, event: Option<PluginEvent>) -> Result {
        let mut transaction = self.db.begin().await?;
        queries::update_bot(&mut *transaction, bot).await?;

        if let Some(event) = event {
            self.core.emit(vec![event]).await?;
        }

        Ok(transaction.commit().await?)
    }
}

fn announce<T: Event>(
    event: &T,
    binding: &ConnectionVersion,
    known: Option<&ConnectedBot>,
) -> Result<PluginEvent> {
    let changed_at = known.map_or(binding.updated_at, |known| known.updated_at);
    event.keyed(format!("{}:{}:{}", T::NAME, binding.bot_id, changed_at.timestamp_micros()))
}

pub async fn find_token(core: &Core, bot_id: Uuid) -> Result<Option<BotToken>> {
    let Some(connection) = core.bot_connection(bot_id).await? else {
        return Ok(None);
    };

    let credential: TelegramCredential = parse(Value::Object(connection.credential))?;
    Ok(Some(credential.bot_token))
}

pub fn listens_to_itself(bot_id: Uuid, subscription: &Value) -> bool {
    let conditions = subscription["filter"]["conditions"].as_array();
    conditions.is_some_and(|conditions| conditions.contains(&own_messages(bot_id)))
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
