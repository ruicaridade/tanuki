use async_trait::async_trait;
use garde::Validate;
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::db::Db;
use crate::error::{Failure, Result};
use crate::event::Occurrence;
use crate::events::WriteRequested;
use crate::models::{Bot, BotConnection};
use crate::plugin::{ActionInfo, Plugin};
use crate::queries::bot as bots;
use crate::queries::connection as connections;
use crate::queries::control as controls;
use crate::schema::connection::{BotConnectionVersion, ConnectionTypeListItem, UnsealedConnection};
use crate::schema::permission::{Decision, ToolPermission};
use crate::schema::workflow::WorkflowDelivery;
use crate::schema::{Invalid, JsonObject, json_schema, parse, schema};
use crate::scope::Scope;
use crate::services::ConnectionResolver;
use crate::tool::ToolContext;
use crate::turn::PluginTurn;

pub trait Fields: DeserializeOwned + JsonSchema + Validate<Context = ()> + Send + Sync + 'static {}

impl<T: DeserializeOwned + JsonSchema + Validate<Context = ()> + Send + Sync + 'static> Fields for T {}

#[schema]
#[derive(Default)]
pub struct NoSettings {}

#[derive(Debug, thiserror::Error, Failure)]
pub enum IntegrationError {
    #[error("Could not verify access. Check the credentials, permissions and provider settings.")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "ConnectionCheckError")]
    Check,
    #[error("The bot connection changed before delivery.")]
    #[failure(name = "ConnectionChangedError")]
    Changed,
}

pub struct ActiveConnection<T: Integration + ?Sized> {
    pub id: Uuid,
    pub name: String,
    pub credential: T::Credential,
    pub settings: T::Settings,
    pub bot_settings: T::BotSettings,
}

impl<T: Integration + ?Sized> ActiveConnection<T> {
    pub fn read(connection: UnsealedConnection) -> Result<Self> {
        Ok(Self {
            id: connection.id,
            name: connection.name,
            credential: parse(connection.credential.into())?,
            settings: parse(connection.settings.into())?,
            bot_settings: parse(connection.bot_settings.into())?,
        })
    }
}

#[async_trait]
pub trait Integration: Plugin {
    type Credential: Fields;
    type Settings: Fields + Serialize;
    type BotSettings: Fields + Serialize;

    const CHECKABLE: bool = false;

    fn description(&self) -> String;

    fn credential_bound_fields(&self) -> &'static [&'static str] {
        &[]
    }

    async fn check_connection(&self, _credential: Self::Credential, _settings: Self::Settings) -> Result {
        Err(IntegrationError::Check.into())
    }

    async fn integrate(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn>;
}

#[async_trait]
pub trait ConnectedPlugin: Send + Sync {
    fn plugin(&self) -> &str;

    fn describe(&self) -> ConnectionTypeListItem;

    fn bound_fields(&self) -> &'static [&'static str];

    fn validate_credential(&self, credential: &JsonObject) -> Result;

    fn read_settings(&self, settings: &JsonObject) -> Result<JsonObject>;

    fn read_bot_settings(&self, settings: &JsonObject) -> Result<JsonObject>;

    async fn check(&self, credential: JsonObject, settings: JsonObject) -> Result;

    async fn connect(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: UnsealedConnection,
    ) -> Result<PluginTurn>;
}

#[async_trait]
impl<T: Integration> ConnectedPlugin for T {
    fn plugin(&self) -> &str {
        self.name()
    }

    fn describe(&self) -> ConnectionTypeListItem {
        ConnectionTypeListItem {
            checkable: T::CHECKABLE,
            plugin: self.name().to_owned(),
            description: self.description(),
            credential_schema: json_schema::<T::Credential>(),
            settings_schema: json_schema::<T::Settings>(),
            bot_settings_schema: json_schema::<T::BotSettings>(),
        }
    }

    fn bound_fields(&self) -> &'static [&'static str] {
        self.credential_bound_fields()
    }

    fn validate_credential(&self, credential: &JsonObject) -> Result {
        parse::<T::Credential>(credential.clone().into()).map(drop)
    }

    fn read_settings(&self, settings: &JsonObject) -> Result<JsonObject> {
        complete::<T::Settings>(settings)
    }

    fn read_bot_settings(&self, settings: &JsonObject) -> Result<JsonObject> {
        complete::<T::BotSettings>(settings)
    }

    async fn check(&self, credential: JsonObject, settings: JsonObject) -> Result {
        self.check_connection(parse(credential.into())?, parse(settings.into())?).await
    }

    async fn connect(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: UnsealedConnection,
    ) -> Result<PluginTurn> {
        self.integrate(scope, context, ActiveConnection::read(connection)?).await
    }
}

fn complete<T: Fields + Serialize>(settings: &JsonObject) -> Result<JsonObject> {
    let parsed: T = parse(settings.clone().into())?;
    Ok(serde_json::from_value(serde_json::to_value(parsed)?)?)
}

#[async_trait]
pub trait IntegrationAction: Integration + ActionInfo {
    fn delivery_permission(&self) -> ToolPermission;

    async fn prepare(
        &self,
        scope: &Scope,
        binding: BotConnectionVersion,
        settings: Self::Settings,
        bot_settings: Self::BotSettings,
        delivery: WorkflowDelivery,
    ) -> Result<Option<Occurrence>>;
}

pub async fn find_deliverable(
    db: &Db,
    bot: &Bot,
    plugin: &str,
    permission: &ToolPermission,
) -> Result<Option<BotConnection>> {
    let Some(assigned) = connections::find_bot_connection(db, bot.id, plugin).await? else {
        return Ok(None);
    };
    let Some(control) = controls::find_control(db, bot.id).await?.filter(|control| !control.paused) else {
        return Ok(None);
    };

    let decision = control.policy().decide(Some(plugin), permission, Some(&assigned.version()));
    Ok((decision == Decision::Allow).then_some(assigned))
}

pub async fn plan<T: IntegrationAction>(
    plugin: &T,
    scope: &Scope,
    bot: &Bot,
    delivery: WorkflowDelivery,
) -> Result<Option<Occurrence>> {
    let permission = plugin.delivery_permission();
    let Some(assigned) = find_deliverable(scope.db(), bot, plugin.name(), &permission).await? else {
        return Ok(None);
    };
    let binding = assigned.version();

    let (Ok(settings), Ok(bot_settings)) =
        (parse(assigned.connection_settings.0.into()), parse(assigned.settings.0.into()))
    else {
        return Ok(None);
    };

    match plugin.prepare(scope, binding, settings, bot_settings, delivery).await {
        Err(error) if error.is::<Invalid>() => Ok(None),
        planned => planned,
    }
}

pub async fn delivery_target<T: Integration>(
    plugin: &str,
    scope: &Scope,
) -> Result<(Bot, ActiveConnection<T>)> {
    let requested = scope.events().cause().and_then(Occurrence::on::<dyn WriteRequested>);
    let binding = requested.as_ref().ok_or(IntegrationError::Changed)?.binding();
    let connections = scope.get::<dyn ConnectionResolver>().await?;
    let connection = connections.resolve_assignment(plugin, binding).await?;
    let bot = bots::get_bot_by_id(scope.db(), binding.bot_id).await?;

    Ok((bot, ActiveConnection::read(connection)?))
}
