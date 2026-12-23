use std::collections::HashMap;
use std::time::Duration;

use tanuki::http::RequestError;
use tanuki::models::{BotConnection, Connection};
use tanuki::plugin::integration::IntegrationError;
use tanuki::prelude::*;
use tanuki::schema::connection::{
    BotConnectionDetail, BotConnectionUpdate, BotConnectionVersion, ConnectionCreate, ConnectionDetail,
    ConnectionListItem, ConnectionPatch, ConnectionTypeListItem, UnsealedConnection,
};
use tanuki::schema::{Invalid, JsonObject};
use tanuki::secrets::SecretSeal;
use tanuki::services::{ConnectionResolver, Connections, Identities};
use tokio::time::timeout;

use crate::queries::{connection as queries, user as users};
use crate::services::quoted;

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error, Failure)]
pub enum ConnectionError {
    #[error("no integration plugin is named '{plugin}'; use one of {}", quoted(known))]
    #[failure(status = NOT_FOUND, name = "IntegrationNotFoundError")]
    IntegrationNotFound { plugin: String, known: Vec<String> },
    #[error("there's no {plugin} connection named '{name}'")]
    #[failure(status = NOT_FOUND, name = "ConnectionNotFoundError")]
    NotFound { plugin: String, name: String },
    #[error("a {plugin} connection named '{name}' already exists")]
    #[failure(status = CONFLICT, name = "ConnectionExistsError")]
    Exists { plugin: String, name: String },
    #[error("the {plugin} connection '{name}' is still assigned to {}; disconnect them first", quoted(bots))]
    #[failure(status = CONFLICT, name = "ConnectionInUseError")]
    InUse { plugin: String, name: String, bots: Vec<String> },
    #[error("the {plugin} {field} isn't valid: {reason}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "ConnectionInvalidError")]
    Invalid { plugin: String, field: &'static str, reason: String },
    #[error("{bot} is already connected to {plugin}; disconnect it first")]
    #[failure(status = CONFLICT, name = "BotConnectionExistsError")]
    BotConnected { bot: String, plugin: String },
    #[error("{bot} isn't connected to {plugin}")]
    #[failure(status = NOT_FOUND, name = "BotConnectionNotFoundError")]
    BotNotConnected { bot: String, plugin: String },
}

#[provider]
fn secret_seal(context: Dep<Context>) -> Result<Arc<SecretSeal>> {
    Ok(Arc::new(SecretSeal::new(context.settings.secret_key.as_ref())))
}

#[derive(Service)]
#[service(dyn ConnectionResolver, dyn Connections)]
pub struct ConnectionService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    secrets: Dep<SecretSeal>,
    identities: Dep<dyn Identities>,
}

#[async_trait]
impl ConnectionResolver for ConnectionService {
    async fn resolve_assignment(
        &self,
        plugin: &str,
        binding: &BotConnectionVersion,
    ) -> Result<UnsealedConnection> {
        let assigned = queries::find_bot_connection(&self.db, binding.bot_id, plugin).await?;
        let assigned = assigned.filter(|assigned| assigned.version() == *binding);
        self.unseal(assigned.ok_or(IntegrationError::Changed)?)
    }

    async fn unsealed(&self, bot: &Bot) -> Result<HashMap<String, UnsealedConnection>> {
        queries::list_bot_connections(&self.db, bot.id)
            .await?
            .into_iter()
            .filter(|assigned| self.context.registry.integration(&assigned.plugin).is_some())
            .map(|assigned| Ok((assigned.plugin.clone(), self.unseal(assigned)?)))
            .collect()
    }
}

#[async_trait]
impl Connections for ConnectionService {
    async fn is_admin(&self, user_id: Option<Uuid>) -> Result<bool> {
        let Some(user_id) = user_id else { return Ok(false) };
        let person = users::find_user(&self.db, user_id).await?;
        Ok(person.is_some_and(|person| self.identities.is_admin(&person)))
    }

    async fn require_admin(&self, user_id: Option<Uuid>) -> Result {
        if self.is_admin(user_id).await? { Ok(()) } else { Err(RequestError::AdminRequired.into()) }
    }

    fn list_types(&self) -> Vec<ConnectionTypeListItem> {
        self.context.registry.integrations().map(ConnectedPlugin::describe).collect()
    }

    async fn list(&self) -> Result<Vec<ConnectionListItem>> {
        queries::list_connections(&self.db).await
    }

    async fn check(&self, plugin: &str, name: &str) -> Result {
        let integration = self.integration(plugin)?;
        let connection = self.get(plugin, name).await?;
        let checked = async {
            let credential = serde_json::from_str(&self.secrets.open(&connection.credential)?)?;
            integration.check(credential, connection.settings.0).await
        };

        match timeout(CHECK_TIMEOUT, checked).await {
            Ok(Ok(())) => Ok(()),
            _ => Err(IntegrationError::Check.into()),
        }
    }

    async fn read(&self, plugin: &str, name: &str) -> Result<ConnectionDetail> {
        self.detail(self.get(plugin, name).await?).await
    }

    async fn create(&self, draft: ConnectionCreate, created_by: Option<Uuid>) -> Result<ConnectionDetail> {
        let (plugin, name) = (draft.plugin.as_str(), draft.name.as_str());
        let exists = || ConnectionError::Exists { plugin: plugin.to_owned(), name: name.to_owned() };
        let integration = self.integration(plugin)?;

        if queries::find_connection(&self.db, plugin, name).await?.is_some() {
            return Err(exists().into());
        }

        let credential = self.seal(integration, &draft.credential)?;
        let settings = checked(plugin, "settings", integration.read_settings(&draft.settings))?;
        let connection = queries::ConnectionCreate {
            plugin,
            name,
            credential: &credential,
            settings: &settings,
            created_by,
        };
        let created = queries::create_connection(&self.db, connection).await?.ok_or_else(exists)?;

        let event = ConnectionCreated {
            connection_id: created.id,
            plugin: created.plugin.clone(),
            name: created.name.clone(),
            created_by,
        };
        self.events.emit(event).await?;
        self.detail(created).await
    }

    async fn update(
        &self,
        plugin: &str,
        name: &str,
        changes: ConnectionPatch,
        updated_by: Option<Uuid>,
    ) -> Result<ConnectionDetail> {
        let integration = self.integration(plugin)?;
        let held = self.get(plugin, name).await?;
        let credential_changed = changes.credential.is_some();

        let credential = match &changes.credential {
            Some(credential) => self.seal(integration, credential)?,
            None => held.credential,
        };
        let settings = match &changes.settings {
            Some(settings) => checked(plugin, "settings", integration.read_settings(settings))?,
            None => held.settings.0.clone(),
        };
        let moved =
            integration.bound_fields().iter().any(|field| settings.get(*field) != held.settings.get(*field));

        if moved && !credential_changed {
            let reason = "provide new credentials when changing the provider address".to_owned();
            return Err(
                ConnectionError::Invalid { plugin: plugin.to_owned(), field: "settings", reason }.into()
            );
        }

        let updated = queries::update_connection(&self.db, held.id, &credential, &settings).await?;
        let event = ConnectionUpdated {
            connection_id: updated.id,
            plugin: updated.plugin.clone(),
            name: updated.name.clone(),
            credential_changed,
            updated_by,
        };
        self.events.emit(event).await?;
        self.detail(updated).await
    }

    async fn delete(&self, plugin: &str, name: &str, deleted_by: Option<Uuid>) -> Result {
        let held = self.get(plugin, name).await?;
        let bots = queries::list_connected_bot_names(&self.db, held.id).await?;

        if !bots.is_empty() {
            return Err(ConnectionError::InUse { plugin: held.plugin, name: held.name, bots }.into());
        }

        queries::delete_connection(&self.db, held.id).await?;
        let event =
            ConnectionDeleted { connection_id: held.id, plugin: held.plugin, name: held.name, deleted_by };
        self.events.emit(event).await?;
        Ok(())
    }

    async fn list_for_bot(&self, bot: &Bot) -> Result<Vec<BotConnectionDetail>> {
        let assigned = queries::list_bot_connections(&self.db, bot.id).await?.into_iter();
        let detail = |found: BotConnection| BotConnectionDetail {
            plugin: found.plugin,
            connection: found.connection_name,
            settings: found.settings.0,
        };
        Ok(assigned.map(detail).collect())
    }

    async fn assign(
        &self,
        bot: &Bot,
        plugin: &str,
        request: BotConnectionUpdate,
        assigned_by: Option<Uuid>,
    ) -> Result<BotConnectionDetail> {
        let (connection, settings) = self.requested(plugin, &request).await?;
        let created =
            queries::create_bot_connection(&self.db, bot, &connection, &settings, assigned_by).await?;

        if created {
            self.announce(bot, &connection, None, assigned_by).await?;
            return Ok(assignment(connection, settings));
        }

        let held = queries::find_bot_connection(&self.db, bot.id, plugin).await?;
        queries::update_bot_connection(&self.db, bot, &connection, &settings, assigned_by).await?;

        let held = held.map(|held| (held.connection_id, held.settings.0));
        let unchanged = held.as_ref().is_some_and(|(id, known)| *id == connection.id && *known == settings);

        if !unchanged {
            self.announce(bot, &connection, held.map(|(id, _)| id), assigned_by).await?;
        }

        Ok(assignment(connection, settings))
    }

    async fn connect(
        &self,
        bot: &Bot,
        plugin: &str,
        request: BotConnectionUpdate,
        assigned_by: Option<Uuid>,
    ) -> Result<BotConnectionDetail> {
        let (connection, settings) = self.requested(plugin, &request).await?;

        if !queries::create_bot_connection(&self.db, bot, &connection, &settings, assigned_by).await? {
            let (bot, plugin) = (bot.name.clone(), plugin.to_owned());
            return Err(ConnectionError::BotConnected { bot, plugin }.into());
        }

        self.announce(bot, &connection, None, assigned_by).await?;
        Ok(assignment(connection, settings))
    }

    async fn unassign(&self, bot: &Bot, plugin: &str, unassigned_by: Option<Uuid>) -> Result {
        let missing =
            || ConnectionError::BotNotConnected { bot: bot.name.clone(), plugin: plugin.to_owned() };
        let held = queries::find_bot_connection(&self.db, bot.id, plugin).await?.ok_or_else(missing)?;

        queries::delete_bot_connection(&self.db, held.id).await?;
        let event = BotConnectionUnassigned {
            bot_id: bot.id,
            plugin: held.plugin,
            connection_id: held.connection_id,
            connection_name: held.connection_name,
            unassigned_by,
        };
        self.events.emit(event).await?;
        Ok(())
    }
}

impl ConnectionService {
    fn integration(&self, plugin: &str) -> Result<&dyn ConnectedPlugin> {
        let registry = &self.context.registry;
        let unknown = || {
            let mut known: Vec<_> = registry.integrations().map(|found| found.plugin().to_owned()).collect();
            known.sort();
            ConnectionError::IntegrationNotFound { plugin: plugin.to_owned(), known }
        };
        Ok(registry.integration(plugin).ok_or_else(unknown)?)
    }

    async fn get(&self, plugin: &str, name: &str) -> Result<Connection> {
        let missing = || ConnectionError::NotFound { plugin: plugin.to_owned(), name: name.to_owned() };
        Ok(queries::find_connection(&self.db, plugin, name).await?.ok_or_else(missing)?)
    }

    async fn requested(
        &self,
        plugin: &str,
        request: &BotConnectionUpdate,
    ) -> Result<(Connection, JsonObject)> {
        let integration = self.integration(plugin)?;
        let connection = self.get(plugin, &request.connection).await?;
        let settings = checked(plugin, "bot settings", integration.read_bot_settings(&request.settings))?;
        Ok((connection, settings))
    }

    async fn detail(&self, connection: Connection) -> Result<ConnectionDetail> {
        Ok(ConnectionDetail {
            bots: queries::list_connected_bot_names(&self.db, connection.id).await?,
            plugin: connection.plugin,
            name: connection.name,
            settings: connection.settings.0,
            created_at: connection.created_at,
            updated_at: connection.updated_at,
        })
    }

    fn seal(&self, integration: &dyn ConnectedPlugin, credential: &JsonObject) -> Result<String> {
        checked(integration.plugin(), "credential", integration.validate_credential(credential))?;
        self.secrets.seal(&serde_json::to_string(credential)?)
    }

    fn unseal(&self, assigned: BotConnection) -> Result<UnsealedConnection> {
        Ok(UnsealedConnection {
            binding: assigned.version(),
            id: assigned.connection_id,
            name: assigned.connection_name,
            credential: serde_json::from_str(&self.secrets.open(&assigned.connection_credential)?)?,
            settings: assigned.connection_settings.0,
            bot_settings: assigned.settings.0,
        })
    }

    async fn announce(
        &self,
        bot: &Bot,
        connection: &Connection,
        previous_connection_id: Option<Uuid>,
        assigned_by: Option<Uuid>,
    ) -> Result {
        let assigned = BotConnectionAssigned {
            bot_id: bot.id,
            plugin: connection.plugin.clone(),
            connection_id: connection.id,
            connection_name: connection.name.clone(),
            previous_connection_id,
            assigned_by,
        };
        self.events.emit(assigned).await?;
        Ok(())
    }
}

fn assignment(connection: Connection, settings: JsonObject) -> BotConnectionDetail {
    BotConnectionDetail { plugin: connection.plugin, connection: connection.name, settings }
}

fn checked<T>(plugin: &str, field: &'static str, validated: Result<T>) -> Result<T> {
    validated.map_err(|error| {
        let Some(invalid) = error.find::<Invalid>() else { return error };
        let problems = invalid.problems.iter().map(|problem| {
            let place = if problem.loc.is_empty() { field.to_owned() } else { problem.loc.join(".") };
            format!("{place}: {}", problem.msg)
        });
        let reason = problems.collect::<Vec<_>>().join("; ");
        ConnectionError::Invalid { plugin: plugin.to_owned(), field, reason }.into()
    })
}
