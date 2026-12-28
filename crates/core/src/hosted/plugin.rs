use std::any::Any;
use std::time::Duration;

use tanuki::hooks::Owner;
use tanuki::http::Router;
use tanuki::plugin::integration::{IntegrationError, NoSettings};
use tanuki::prelude::*;
use tanuki::protocol::{
    ConnectionCheck, OtherConnection, PluginBot, PluginConnection, PluginContext, PluginEvent,
    PluginOccurrence,
};
use tanuki::queries::connection as connections;
use tanuki::schema::connection::{ConnectionTypeListItem, UnsealedConnection};
use tanuki::schema::{JsonObject, json_schema};
use tanuki::skills::SkillDirectory;
use tanuki::tool::ToolSpec;

use crate::hosted::access::{Grant, WorkspaceGrant};
use crate::hosted::avatars;
use crate::hosted::definition::{ConnectionFields, Definition};
use crate::hosted::events::{About, EventRefused, HostedKind, describe};
use crate::hosted::fields::Fields;
use crate::hosted::host::{Program, QUESTION_LIMIT};
use crate::queries::connection as queries;

const CORE_CRATE: &str = "tanuki";

#[derive(Clone)]
pub struct HostedPlugin {
    pub definition: &'static Definition,
    pub program: Arc<Program>,
}

impl HostedPlugin {
    pub fn new(definition: &'static Definition, program: Arc<Program>) -> Self {
        Self { definition, program }
    }

    pub fn of(plugin: &Arc<dyn Plugin>) -> Option<&Self> {
        let plugin: &dyn Any = &**plugin;
        plugin.downcast_ref()
    }

    pub fn label(&self) -> &'static str {
        self.definition.name()
    }

    pub fn require_kind(&self, event_type: &str) -> Result<&'static HostedKind> {
        let found = self.definition.kind(event_type);
        Ok(found.ok_or_else(|| EventRefused::new(event_type, "it isn't in the plugin's manifest"))?)
    }

    pub fn owns(&self, event: &Occurrence) -> bool {
        self.definition.kind(event.name()).is_some_and(|declared| std::ptr::eq(declared.kind, event.kind()))
    }

    pub fn may_see(&self, event: &Occurrence) -> Result<bool> {
        if self.owns(event) {
            return Ok(true);
        }

        if event.kind().crate_name != CORE_CRATE {
            return Ok(false);
        }

        Ok(self.is_told(event) || self.definition.any_hook_wants(event)?)
    }

    fn is_told(&self, event: &Occurrence) -> bool {
        let name = self.label();

        if let Some(message) = event.on::<BotMessageRequested>() {
            return message.destination.answers(name) || message.destination.is_channel_of(name);
        }

        if let Some(notice) = event.on::<BotNoticeRequested>() {
            return notice.conversation.plugin == name;
        }

        if let Some(failure) = event.on::<HookFailed>() {
            return failure.hook.strip_prefix(name).is_some_and(|hook| hook.starts_with('.'));
        }

        self.definition.chat().is_some()
            && event.on::<dyn TurnEvent>().is_some_and(|event| event.turn().answered_by(name))
    }

    pub fn describe_seen(&self, event: &Occurrence) -> Result<PluginOccurrence> {
        let described = describe(event)?;
        let hidden = !self.may_see(event)?;
        Ok(if hidden { PluginOccurrence { data: JsonObject::new(), ..described } } else { described })
    }

    pub fn describe_bot(&self, bot: &Bot) -> PluginBot {
        let address = Some(self.program.access.public_url()).filter(|address| !address.is_empty());

        PluginBot {
            id: bot.id,
            name: bot.name.clone(),
            display_name: bot.display_name.clone(),
            avatar_url: address.map(|address| {
                let path = avatars::path(bot);
                format!("{address}/plugins/{}{path}", self.label())
            }),
        }
    }

    pub async fn describe_connection(&self, db: &Db, held: PluginConnection) -> Result<PluginConnection> {
        let others = queries::list_other_connections(db, self.label(), held.id).await?;
        let others = others.into_iter().map(|(name, settings)| OtherConnection { name, settings });

        Ok(PluginConnection {
            bots: connections::list_connected_bot_names(db, held.id).await?,
            others: others.collect(),
            ..held
        })
    }

    pub fn describe_call(
        &self,
        context: &ToolContext,
        connection: Option<PluginConnection>,
        keeps_existing: bool,
        limit: Duration,
    ) -> Result<(PluginContext, Grant)> {
        let wanted = context.workspace.as_ref().and_then(|workspace| workspace.wanted());
        let grant = Grant {
            cause: context.events.cause().map(Occurrence::id),
            workspace: wanted.map(|wanted| WorkspaceGrant::new(wanted, keeps_existing)),
            ..Grant::default()
        };
        let participants = context.participants.all().into_iter().map(Option::unwrap_or_default);
        let described = PluginContext {
            bot: self.describe_bot(&context.bot),
            connection,
            operation_id: context.operation_id,
            origin: context.origin.as_ref().map(|origin| self.describe_seen(origin)).transpose()?,
            speaker_user_id: context.speaker_user_id(),
            participants: participants.collect(),
            workspace: grant.workspace.is_some(),
            core: Some(self.program.core(limit, grant.clone())?),
        };
        Ok((described, grant))
    }

    pub fn read_events(
        &self,
        events: Vec<PluginEvent>,
        about: About,
    ) -> Result<Vec<(Occurrence, Option<Duration>)>> {
        let read = |event: PluginEvent| {
            let delay = event.delay_seconds.map(Duration::from_secs);
            Ok((self.require_kind(&event.event_type)?.occurrence(event, about)?, delay))
        };
        events.into_iter().map(read).collect()
    }

    pub async fn record(&self, sink: &EventSink, events: Vec<PluginEvent>, about: About) -> Result {
        for (event, delay) in self.read_events(events, about)? {
            match delay {
                Some(delay) => sink.emit_after(delay, event).await?,
                None => sink.emit(event).await?,
            };
        }

        Ok(())
    }

    fn fields(&self) -> Option<&'static ConnectionFields> {
        self.definition.connection.as_ref()
    }
}

pub fn unseal(connection: UnsealedConnection) -> PluginConnection {
    PluginConnection {
        id: connection.id,
        name: connection.name,
        credential: connection.credential,
        settings: connection.settings,
        bot_settings: connection.bot_settings,
        bots: Vec::new(),
        others: Vec::new(),
        updated_at: Some(connection.binding.connection_updated_at),
        assigned_at: Some(connection.binding.updated_at),
    }
}

impl Owner for HostedPlugin {
    fn name(&self) -> &str {
        self.definition.name()
    }
}

impl Roles for HostedPlugin {
    fn crate_name(&self) -> &'static str {
        env!("CARGO_CRATE_NAME")
    }

    fn health_source(&self) -> Option<&dyn HealthSource> {
        Some(self)
    }

    fn event_source(&self) -> Option<&dyn EventSource> {
        self.definition.manifest.webhook.then_some(self)
    }

    fn turn_source(&self) -> Option<&dyn TurnSource> {
        (self.definition.chat().is_some() || self.definition.converses()).then_some(self)
    }

    fn observer(&self) -> Option<&dyn Observer> {
        self.definition.is_observed().then_some(self)
    }

    fn dashboard_frontend(&self) -> Option<&dyn DashboardFrontend> {
        self.definition.pages.map(|_| self as &dyn DashboardFrontend)
    }

    fn dashboard_routes(&self) -> Option<&dyn DashboardRoutes> {
        let mut routes = self.definition.manifest.routes.iter();
        routes.any(|route| route.dashboard).then_some(self)
    }

    fn workflow_action(&self) -> Option<&dyn WorkflowAction> {
        (self.definition.manifest.action.is_some() || self.definition.channels().is_some()).then_some(self)
    }

    fn integration(&self) -> Option<&dyn ConnectedPlugin> {
        self.fields().map(|_| self as &dyn ConnectedPlugin)
    }

    fn reply_channel(&self) -> Option<&dyn AnswersPeople> {
        self.definition.chat().map(|_| self as &dyn AnswersPeople)
    }

    fn channels(&self) -> Option<&dyn Channels> {
        self.definition.channels().map(|_| self as &dyn Channels)
    }
}

#[async_trait]
impl Plugin for HostedPlugin {
    fn permissions(&self) -> Vec<ToolPermission> {
        self.definition.permissions()
    }

    fn open_permission(&self, name: &str) -> Option<ToolPermission> {
        self.definition.open_permissions.find(name)
    }

    fn skills(&self) -> Vec<SkillDirectory> {
        self.definition.skills.iter().cloned().collect()
    }

    fn events(&self) -> Vec<&'static Kind> {
        self.definition.kinds.iter().map(|declared| declared.kind).collect()
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        vec![&self.definition.simulated]
    }

    fn schedules(&self) -> Vec<Schedule> {
        let schedules = self.definition.manifest.schedules.iter();
        schedules.map(|schedule| Schedule::new(&schedule.name, &schedule.cron)).collect()
    }

    fn routes(&self) -> Router {
        avatars::router().merge(self.web_routes(false))
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        self.join(scope, context, None).await
    }
}

#[async_trait]
impl ConnectedPlugin for HostedPlugin {
    fn plugin(&self) -> &str {
        self.label()
    }

    fn describe(&self) -> ConnectionTypeListItem {
        let schema = |field: fn(&ConnectionFields) -> &Fields| {
            self.fields().map(field).map_or_else(json_schema::<NoSettings>, |fields| fields.schema.clone())
        };
        let connection = self.definition.manifest.connection.as_ref();

        ConnectionTypeListItem {
            checkable: connection.is_some_and(|connection| connection.checkable),
            plugin: self.label().to_owned(),
            description: self.definition.manifest.description.clone(),
            credential_schema: schema(|connection| &connection.credential),
            settings_schema: schema(|connection| &connection.settings),
            bot_settings_schema: schema(|connection| &connection.bot_settings),
        }
    }

    fn bound_fields(&self) -> &'static [&'static str] {
        self.fields().map(|fields| &*fields.bound).unwrap_or_default()
    }

    fn validate_credential(&self, credential: &JsonObject) -> Result {
        self.fields().map_or(Ok(()), |fields| fields.credential.check(credential))
    }

    fn read_settings(&self, settings: &JsonObject) -> Result<JsonObject> {
        self.fields().map_or_else(|| Ok(settings.clone()), |fields| fields.settings.complete(settings))
    }

    fn read_bot_settings(&self, settings: &JsonObject) -> Result<JsonObject> {
        self.fields().map_or_else(|| Ok(settings.clone()), |fields| fields.bot_settings.complete(settings))
    }

    async fn check(&self, credential: JsonObject, settings: JsonObject) -> Result {
        let core = Some(self.program.core(QUESTION_LIMIT, Grant::default())?);
        let question = ConnectionCheck { credential, settings, core };
        let answered: Option<JsonObject> = self.program.ask("check", &question, QUESTION_LIMIT).await?;
        answered.map(drop).ok_or_else(|| IntegrationError::Check.into())
    }

    async fn connect(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: UnsealedConnection,
    ) -> Result<PluginTurn> {
        let connection = self.describe_connection(scope.db(), unseal(connection)).await?;
        self.join(scope, context, Some(connection)).await
    }
}
