use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{PluginConnection, PluginEvent, PluginFailure};
use tanuki_plugin::{Core, Refusal};
use url::Url;
use uuid::Uuid;

use crate::api::PhotonApi;
use crate::connection::Project;
use crate::errors::{MessageError, Result};
use crate::events::{
    Event, ImessageBotConnected, ImessageBotRefused, ImessageReceived, ImessageWebhookRequested,
};
use crate::models::ConnectedBot;
use crate::{NAME, queries};

const ENABLED: &str = "enabled";
const RELEASE_SECONDS: u64 = 5;

struct Webhook {
    destination_id: String,
    secret_sealed: String,
}

pub struct Connector {
    pub db: PgPool,
    pub api: Arc<PhotonApi>,
    pub core: Core,
}

impl Connector {
    pub async fn require_project(&self, bot_id: Uuid) -> Result<Project> {
        let found = self.core.bot_connection(bot_id).await;
        let connection = found.map_err(nothing_written)?.ok_or(MessageError::Disconnected)?;
        Ok(Project::read(connection.credential, connection.settings)?)
    }

    pub async fn request(&self, bot_id: Uuid, previous: Option<Uuid>) -> Result<Vec<PluginEvent>> {
        let mut requests = vec![ImessageWebhookRequested { bot_id }.draft()];

        if let Some(previous) = previous {
            requests.extend(self.request_sharing(previous).await?);
        }

        Ok(requests)
    }

    pub async fn request_all(&self) -> Result<Vec<PluginEvent>> {
        let connected = queries::list_bots(&self.db).await?;
        Ok(connected.iter().map(|bot| ImessageWebhookRequested { bot_id: bot.bot_id }.draft()).collect())
    }

    pub async fn request_sharing(&self, connection_id: Uuid) -> Result<Vec<PluginEvent>> {
        let sharing = queries::list_sharing_bots(&self.db, connection_id).await?;
        Ok(sharing.into_iter().map(|bot_id| ImessageWebhookRequested { bot_id }.draft()).collect())
    }

    pub async fn forget(&self, bot_id: Uuid, operation_id: Uuid, forgotten_at: DateTime<Utc>) -> Result {
        let mut transaction = self.db.begin().await?;
        let Some(connection_id) = queries::delete_bot(&mut *transaction, bot_id, forgotten_at).await? else {
            return Ok(());
        };

        let sharing = queries::list_sharing_bots(&mut *transaction, connection_id).await?;
        let requests: Vec<_> = sharing
            .into_iter()
            .map(|bot_id| PluginEvent {
                key: Some(format!("{}:{operation_id}:{bot_id}", ImessageWebhookRequested::NAME)),
                delay_seconds: Some(RELEASE_SECONDS),
                ..ImessageWebhookRequested { bot_id }.draft()
            })
            .collect();

        if !requests.is_empty() {
            self.core.emit(requests).await?;
        }

        Ok(transaction.commit().await?)
    }

    pub async fn connect(
        &self,
        bot_id: Uuid,
        operation_id: Uuid,
        final_attempt: bool,
    ) -> Result<Vec<PluginEvent>> {
        let Some(connection) = self.core.bot_connection(bot_id).await? else {
            self.forget(bot_id, operation_id, Utc::now()).await?;
            return Ok(Vec::new());
        };

        let PluginConnection { id: connection_id, credential, settings, .. } = connection;
        let project = Project::read(credential, settings)?;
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

        match self.register(bot_id, &project, known.as_ref()).await {
            Ok(webhook) => {
                connected.project_id = Some(project.id);
                connected.destination_id = Some(webhook.destination_id);
                connected.secret_sealed = Some(webhook.secret_sealed);

                let mut transaction = self.db.begin().await?;
                queries::update_bot(&mut *transaction, &connected, Utc::now()).await?;

                if known.is_none() {
                    self.announce(bot_id, operation_id).await?;
                }

                transaction.commit().await?;
                Ok(Vec::new())
            }
            Err(error) if final_attempt || error.cannot_work() => {
                let reason = error.to_string();

                if let Some(known) = known.filter(|_| !error.cannot_work()) {
                    connected = ConnectedBot { connection_id, ..known };
                }

                connected.problem = Some(reason.clone());
                queries::update_bot(&self.db, &connected, Utc::now()).await?;
                Ok(vec![ImessageBotRefused { bot_id, reason }.draft()])
            }
            Err(error) => Err(error),
        }
    }

    async fn announce(&self, bot_id: Uuid, operation_id: Uuid) -> Result {
        self.core.ensure_subscription(bot_id, &answer_people(bot_id)).await?;

        let key = format!("{}:{operation_id}", ImessageBotConnected::NAME);
        self.core.emit(vec![ImessageBotConnected { bot_id }.keyed(key)]).await?;
        Ok(())
    }

    async fn register(
        &self,
        bot_id: Uuid,
        project: &Project,
        known: Option<&ConnectedBot>,
    ) -> Result<Webhook> {
        let url = webhook_url(self.core.public_url(), bot_id)?;

        if queries::exists_other_bot(&self.db, &project.id, bot_id).await? {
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

        Ok(Webhook { destination_id: created.id, secret_sealed: self.core.seal(&secret).await? })
    }
}

pub fn nothing_written(Refusal(failure): Refusal) -> Refusal {
    Refusal(PluginFailure { unwritten: true, ..failure })
}

pub fn listens_to_itself(bot_id: Uuid, subscription: &Map<String, Value>) -> bool {
    let conditions = subscription.get("filter").and_then(|filter| filter["conditions"].as_array());
    conditions.is_some_and(|conditions| conditions.contains(&from_people_of(bot_id)))
}

fn from_people_of(bot_id: Uuid) -> Value {
    json!({ "field": "bot_id", "operator": "equals", "value": bot_id })
}

fn answer_people(bot_id: Uuid) -> Value {
    json!({
        "event_type": ImessageReceived::NAME,
        "filter": { "conditions": [from_people_of(bot_id)], "in_conversation": false },
        "delivery": "origin",
    })
}

fn webhook_url(public_url: &str, bot_id: Uuid) -> Result<Url, MessageError> {
    let public_url = Url::parse(public_url).ok().filter(|url| url.scheme() == "https");
    let public_url = public_url.ok_or(MessageError::Address)?;
    let mut webhook = public_url.join(&format!("/events/{NAME}")).map_err(|_| MessageError::Address)?;

    webhook.query_pairs_mut().append_pair("bot", &bot_id.to_string());
    Ok(webhook)
}
