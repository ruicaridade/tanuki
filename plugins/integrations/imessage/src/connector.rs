use tanuki::clock::utc_now;
use tanuki::events::TurnDelivery;
use tanuki::prelude::*;
use tanuki::schema::connection::UnsealedConnection;
use tanuki::schema::subscription::{SubscriptionCondition, SubscriptionCreate, SubscriptionFilter};
use tanuki::secrets::SecretSeal;
use tanuki::services::{Author, Bots, ConnectionResolver, Subscriptions};
use url::Url;

use crate::api::{PhotonApi, refused};
use crate::connection::Project;
use crate::errors::MessageError;
use crate::events::{ImessageBotConnected, ImessageBotRefused, ImessageReceived, ImessageWebhookRequested};
use crate::models::ConnectedBot;
use crate::{Imessage, NAME, queries};

const BOT_FIELD: &str = "bot_id";
const ENABLED: &str = "enabled";

struct Webhook {
    destination_id: String,
    secret_sealed: String,
}

#[derive(Service)]
pub struct Connector {
    db: Db,
    api: Dep<PhotonApi>,
    bots: Dep<dyn Bots>,
    connections: Dep<dyn ConnectionResolver>,
    subscriptions: Dep<dyn Subscriptions>,
    seal: Dep<SecretSeal>,
    context: Dep<Context>,
    events: EventSink,
}

impl Connector {
    pub async fn require_project(&self, bot_id: Uuid) -> Result<Project> {
        let bot = self.bots.find(bot_id).await?.ok_or(MessageError::Disconnected)?;
        let connection = self.find_connection(&bot).await?.ok_or(MessageError::Disconnected)?;
        Ok(Project::new(connection.credential, connection.settings))
    }

    pub async fn request(&self, bot_id: Uuid) -> Result {
        self.events.emit(ImessageWebhookRequested { bot_id }).await?;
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

        let connection_id = connection.id;
        let project = Project::new(connection.credential, connection.settings);
        let known = queries::find_bot(&self.db, bot_id)
            .await?
            .filter(|known| known.project_id.as_ref() == Some(&project.id));
        let mut connected = ConnectedBot {
            bot_id,
            connection_id,
            project_id: None,
            destination_id: None,
            secret_sealed: None,
            problem: None,
        };

        match self.register(&bot, &project, known.as_ref()).await {
            Ok(webhook) => {
                connected.project_id = Some(project.id);
                connected.destination_id = Some(webhook.destination_id);
                connected.secret_sealed = Some(webhook.secret_sealed);
                queries::update_bot(&self.db, &connected, utc_now()).await?;

                if known.is_some() {
                    return Ok(());
                }

                self.subscriptions.ensure(&bot, answer_people(&bot), &Author::system(NAME)).await?;
                self.events.emit(ImessageBotConnected { bot_id }).await?;
            }
            Err(error) if final_attempt || cannot_work(&error) => {
                let reason = error.to_string();

                if let Some(known) = known.filter(|_| !cannot_work(&error)) {
                    connected = ConnectedBot { connection_id, ..known };
                }

                connected.problem = Some(reason.clone());
                queries::update_bot(&self.db, &connected, utc_now()).await?;
                self.events.emit(ImessageBotRefused { bot_id, reason }).await?;
            }
            Err(error) => return Err(error),
        }

        Ok(())
    }

    async fn register(&self, bot: &Bot, project: &Project, known: Option<&ConnectedBot>) -> Result<Webhook> {
        let url = webhook_url(self.context.settings.public_url.as_ref(), bot.id)?;

        if queries::exists_other_bot(&self.db, &project.id, bot.id).await? {
            return Err(MessageError::ProjectTaken.into());
        }

        let mut kept = None;

        for destination in self.api.list_destinations(project).await? {
            if destination.url != url.as_str() {
                continue;
            }

            let secret = known
                .filter(|known| known.destination_id.as_ref() == Some(&destination.id))
                .and_then(|known| known.secret_sealed.clone())
                .filter(|_| destination.status == ENABLED);

            match secret {
                Some(secret_sealed) => {
                    kept = Some(Webhook { destination_id: destination.id, secret_sealed });
                }
                None => self.api.delete_destination(project, &destination.id).await?,
            }
        }

        if let Some(kept) = kept {
            return Ok(kept);
        }

        let created = self.api.create_destination(project, url.as_str()).await?;
        let secret = match created.signing_secret {
            Some(secret) => secret,
            None => self.api.rotate_secret(project, &created.id).await?,
        };

        Ok(Webhook { destination_id: created.id, secret_sealed: self.seal.seal(&secret)? })
    }

    async fn find_connection(&self, bot: &Bot) -> Result<Option<ActiveConnection<Imessage>>> {
        let connection: Option<UnsealedConnection> = self.connections.unsealed(bot).await?.remove(NAME);
        connection.map(ActiveConnection::read).transpose()
    }
}

fn cannot_work(error: &Error) -> bool {
    error.is::<MessageError>() || refused(error)
}

pub fn listens_to_itself(bot: &Bot, filter: &SubscriptionFilter) -> bool {
    filter.conditions.contains(&SubscriptionCondition::equals(BOT_FIELD, bot.id.to_string()))
}

fn answer_people(bot: &Bot) -> SubscriptionCreate {
    SubscriptionCreate {
        event_type: ImessageReceived::NAME.parse().expect("an event name fits"),
        filter: SubscriptionFilter {
            conditions: vec![SubscriptionCondition::equals(BOT_FIELD, bot.id.to_string())],
            in_conversation: false,
        },
        instruction: None,
        delivery: TurnDelivery::Origin,
        expires_at: None,
    }
}

fn webhook_url(public_url: Option<&Url>, bot_id: Uuid) -> Result<Url, MessageError> {
    let public_url = public_url.filter(|url| url.scheme() == "https").ok_or(MessageError::Address)?;
    let mut webhook = public_url.join(&format!("/events/{NAME}")).map_err(|_| MessageError::Address)?;

    webhook.query_pairs_mut().append_pair("bot", &bot_id.to_string());
    Ok(webhook)
}
