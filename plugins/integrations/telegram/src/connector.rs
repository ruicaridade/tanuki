use tanuki::clock::utc_now;
use tanuki::events::TurnDelivery;
use tanuki::prelude::*;
use tanuki::schema::connection::UnsealedConnection;
use tanuki::schema::subscription::{SubscriptionCondition, SubscriptionCreate, SubscriptionFilter};
use tanuki::services::{Author, Bots, ConnectionResolver, Subscriptions};
use url::Url;

use crate::api::{TelegramApi, refused};
use crate::connection::BotToken;
use crate::errors::TelegramError;
use crate::events::{
    TelegramBotConnected, TelegramBotRefused, TelegramMessageReceived, TelegramWebhookRequested,
};
use crate::models::ConnectedBot;
use crate::{NAME, Telegram, queries};

const BOT_FIELD: &str = "bot_id";

#[derive(Service)]
pub struct Connector {
    db: Db,
    api: Dep<TelegramApi>,
    bots: Dep<dyn Bots>,
    connections: Dep<dyn ConnectionResolver>,
    subscriptions: Dep<dyn Subscriptions>,
    context: Dep<Context>,
    events: EventSink,
}

impl Connector {
    pub async fn find_token(&self, bot: &Bot) -> Result<Option<BotToken>> {
        Ok(self.find_connection(bot).await?.map(|connection| connection.credential.bot_token))
    }

    pub async fn require_token(&self, bot_id: Uuid) -> Result<BotToken> {
        let bot = self.bots.find(bot_id).await?.ok_or(TelegramError::Disconnected)?;
        Ok(self.find_token(&bot).await?.ok_or(TelegramError::Disconnected)?)
    }

    pub async fn request(&self, bot_id: Uuid) -> Result {
        self.events.emit(TelegramWebhookRequested { bot_id }).await?;
        Ok(())
    }

    pub async fn request_all(&self) -> Result {
        for connected in queries::list_bots(&self.db).await? {
            self.request(connected.bot_id).await?;
        }

        Ok(())
    }

    pub async fn request_sharing(&self, connection_id: Uuid) -> Result {
        for connected in queries::list_bots(&self.db).await? {
            if connected.connection_id == connection_id {
                self.request(connected.bot_id).await?;
            }
        }

        Ok(())
    }

    pub async fn forget(&self, bot_id: Uuid) -> Result {
        let Some(forgotten) = queries::find_bot(&self.db, bot_id).await? else {
            return Ok(());
        };

        queries::delete_bot(&self.db, bot_id).await?;
        self.request_sharing(forgotten.connection_id).await
    }

    pub async fn connect(&self, bot_id: Uuid, final_attempt: bool) -> Result {
        let Some(bot) = self.bots.find(bot_id).await? else {
            return Ok(());
        };
        let Some(connection) = self.find_connection(&bot).await? else {
            return self.forget(bot_id).await;
        };

        let known = queries::find_bot(&self.db, bot_id).await?;
        let mut connected = ConnectedBot {
            bot_id,
            connection_id: connection.id,
            telegram_id: None,
            username: None,
            problem: None,
        };

        match self.register(&bot, &connection.credential.bot_token).await {
            Ok((telegram_id, username)) => {
                (connected.telegram_id, connected.username) = (Some(telegram_id), Some(username.clone()));
                queries::update_bot(&self.db, &connected, utc_now()).await?;

                if known.is_some_and(|known| known.telegram_id == Some(telegram_id)) {
                    return Ok(());
                }

                self.subscriptions.ensure(&bot, answer_people(&bot), &Author::system(NAME)).await?;
                self.events.emit(TelegramBotConnected { bot_id, username }).await?;
            }
            Err(error) if final_attempt || cannot_work(&error) => {
                let reason = error.to_string();
                connected.problem = Some(reason.clone());

                if let Some(known) = known.filter(|_| !cannot_work(&error)) {
                    (connected.telegram_id, connected.username) = (known.telegram_id, known.username);
                }

                queries::update_bot(&self.db, &connected, utc_now()).await?;
                self.events.emit(TelegramBotRefused { bot_id, reason }).await?;
            }
            Err(error) => return Err(error),
        }

        Ok(())
    }

    async fn register(&self, bot: &Bot, token: &BotToken) -> Result<(i64, String)> {
        let webhook = webhook_url(self.context.settings.public_url.as_ref(), bot.id)?;
        let me = self.api.get_me(token).await?;

        if queries::exists_other_bot(&self.db, me.id, bot.id).await? {
            return Err(TelegramError::TokenTaken.into());
        }

        self.api.set_webhook(token, &webhook).await?;
        Ok((me.id, me.username))
    }

    async fn find_connection(&self, bot: &Bot) -> Result<Option<ActiveConnection<Telegram>>> {
        let connection: Option<UnsealedConnection> = self.connections.unsealed(bot).await?.remove(NAME);
        connection.map(ActiveConnection::read).transpose()
    }
}

fn cannot_work(error: &Error) -> bool {
    error.is::<TelegramError>() || refused(error)
}

pub fn listens_to_itself(bot: &Bot, filter: &SubscriptionFilter) -> bool {
    filter.conditions.contains(&SubscriptionCondition::equals(BOT_FIELD, bot.id.to_string()))
}

fn answer_people(bot: &Bot) -> SubscriptionCreate {
    let conditions = vec![
        SubscriptionCondition::equals(BOT_FIELD, bot.id.to_string()),
        SubscriptionCondition::equals("addressed", true),
    ];

    SubscriptionCreate {
        event_type: TelegramMessageReceived::NAME.parse().expect("an event name fits"),
        filter: SubscriptionFilter { conditions, in_conversation: false },
        instruction: None,
        delivery: TurnDelivery::Origin,
        expires_at: None,
    }
}

fn webhook_url(public_url: Option<&Url>, bot_id: Uuid) -> Result<Url, TelegramError> {
    let public_url = public_url.filter(|url| url.scheme() == "https").ok_or(TelegramError::Address)?;
    let mut webhook = public_url.join(&format!("/events/{NAME}")).map_err(|_| TelegramError::Address)?;

    webhook.query_pairs_mut().append_pair("bot", &bot_id.to_string());
    Ok(webhook)
}
