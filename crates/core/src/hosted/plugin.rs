use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use tanuki::hooks::Owner;
use tanuki::http::Router;
use tanuki::plugin::integration::{IntegrationError, NoSettings, find_deliverable};
use tanuki::prelude::*;
use tanuki::protocol::{
    ConnectionCheck, DeliveryAnswer, DeliveryRequest, OfferedServer, OtherConnection, PluginBot,
    PluginConnection, PluginContext, TokenAnswer, TokenRequest, TurnOffer,
};
use tanuki::queries::connection as connections;
use tanuki::schema::connection::{ConnectionTypeListItem, UnsealedConnection};
use tanuki::schema::workflow::WorkflowInvocation;
use tanuki::schema::{JsonObject, json_schema};
use tanuki::skills::SkillDirectory;
use tanuki::tracing::warn;
use tanuki::turn::{McpServer, ServerToken, TokenIssuer};

use crate::hosted::avatars;
use crate::hosted::host::{HostError, PluginHost};
use crate::hosted::manifest::{ActionManifest, ConnectionFields, Definition};
use crate::hosted::tools::HostedTools;
use crate::queries::connection as queries;

const PREVIEW: &str = "Preview";

pub struct HostedPlugin {
    definition: &'static Definition,
    host: Arc<PluginHost>,
}

struct HostedToken {
    host: Arc<PluginHost>,
    plugin: &'static str,
    context: PluginContext,
    server: String,
}

struct Delivery<'a> {
    target: &'a str,
    text: String,
    title: &'a str,
}

impl HostedPlugin {
    pub fn new(definition: &'static Definition, host: Arc<PluginHost>) -> Self {
        Self { definition, host }
    }

    fn label(&self) -> &'static str {
        self.definition.name()
    }

    fn fields(&self) -> Option<&'static ConnectionFields> {
        self.definition.connection.as_ref()
    }

    fn action(&self) -> Option<&'static ActionManifest> {
        self.definition.manifest.action.as_ref()
    }

    async fn describe_bot(&self, scope: &Scope, bot: &Bot) -> Result<PluginBot> {
        let context: Dep<Context> = scope.get().await?;
        let avatar_url = context.settings.public_url.as_ref().map(|url| {
            let address = url.as_str().trim_end_matches('/');
            format!("{address}/plugins/{}{}", self.label(), avatars::path(bot))
        });

        Ok(PluginBot {
            id: bot.id,
            name: bot.name.clone(),
            display_name: bot.display_name.clone(),
            avatar_url,
        })
    }

    async fn describe_connection(&self, db: &Db, held: PluginConnection) -> Result<PluginConnection> {
        let others = queries::list_other_connections(db, self.label(), held.id).await?;
        let others = others.into_iter().map(|(name, settings)| OtherConnection { name, settings });

        Ok(PluginConnection {
            bots: connections::list_connected_bot_names(db, held.id).await?,
            others: others.collect(),
            ..held
        })
    }

    async fn open(&self, context: PluginContext) -> Result<PluginTurn> {
        let offer: Option<TurnOffer> = self.host.ask(self.label(), "turn", &context).await?;
        let TurnOffer { instructions, tools, servers } = offer.unwrap_or_default();
        let toolset = HostedTools::open(
            self.definition,
            context.clone(),
            self.host.tools(self.label()),
            tools.as_deref(),
        )
        .await?;
        let servers = servers.into_iter().map(|OfferedServer { name, url, read_prefixes }| McpServer {
            token: ServerToken::Issued(Arc::new(HostedToken {
                host: self.host.clone(),
                plugin: self.label(),
                context: context.clone(),
                server: name.clone(),
            })),
            read_prefixes,
            ..McpServer::new(url, name)
        });

        Ok(PluginTurn { instructions, servers: servers.collect(), ..PluginTurn::default() }
            .tool(Arc::new(toolset)))
    }

    async fn open_or_explain(&self, context: PluginContext) -> Result<PluginTurn> {
        match self.open(context).await {
            Ok(turn) => Ok(turn),
            Err(error) if error.internal() => Err(error),
            Err(error) => {
                let plugin = self.label();
                warn!(plugin, ?error, "a plugin didn't join a turn");
                Ok(PluginTurn::default().instructions(format!(
                    "## {plugin}\nYour {plugin} tools are unavailable this turn, because the plugin doesn't \
                    answer. Say so if someone needs them."
                )))
            }
        }
    }

    async fn plan(&self, scope: &Scope, bot: &Bot, delivery: Delivery<'_>) -> Result<Option<Occurrence>> {
        let Some(action) = self.action() else {
            return Ok(None);
        };
        let Some(permission) = self.definition.tool(&action.tool) else {
            return Ok(None);
        };
        let Some(assigned) = find_deliverable(scope.db(), bot, self.label(), permission).await? else {
            return Ok(None);
        };

        let binding = assigned.version();
        let held = PluginConnection {
            id: assigned.connection_id,
            name: assigned.connection_name,
            credential: JsonObject::new(),
            settings: assigned.connection_settings.0,
            bot_settings: assigned.settings.0,
            bots: Vec::new(),
            others: Vec::new(),
            updated_at: Some(assigned.connection_updated_at),
            assigned_at: Some(assigned.updated_at),
        };
        let request = DeliveryRequest {
            context: plain_context(
                self.describe_bot(scope, bot).await?,
                Some(self.describe_connection(scope.db(), held).await?),
            ),
            target: delivery.target.to_owned(),
            text: delivery.text,
            title: delivery.title.to_owned(),
        };
        let answer: Option<DeliveryAnswer> = self.host.ask(self.label(), "deliver", &request).await?;

        Ok(answer.and_then(|answer| answer.arguments).map(|arguments| {
            let (plugin, tool) = (self.label().to_owned(), action.tool.clone());
            DeliveryRequested { binding, plugin, tool, arguments }.into_occurrence()
        }))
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

    fn integration(&self) -> Option<&dyn ConnectedPlugin> {
        self.fields().map(|_| self as &dyn ConnectedPlugin)
    }

    fn workflow_action(&self) -> Option<&dyn WorkflowAction> {
        self.action().map(|_| self as &dyn WorkflowAction)
    }
}

#[async_trait]
impl Plugin for HostedPlugin {
    fn permissions(&self) -> Vec<ToolPermission> {
        self.definition.manifest.tools.clone()
    }

    fn skills(&self) -> Vec<SkillDirectory> {
        self.definition.skills.iter().cloned().collect()
    }

    fn events(&self) -> Vec<&'static Kind> {
        self.definition.kinds.iter().map(|declared| declared.kind).collect()
    }

    fn routes(&self) -> Router {
        avatars::router()
    }

    async fn turn(&self, scope: &Scope, context: &ToolContext) -> Result<PluginTurn> {
        let bot = self.describe_bot(scope, &context.bot).await?;
        self.open_or_explain(plain_context(bot, None)).await
    }
}

#[async_trait]
impl ConnectedPlugin for HostedPlugin {
    fn plugin(&self) -> &str {
        self.label()
    }

    fn describe(&self) -> ConnectionTypeListItem {
        let connection = self.definition.manifest.connection.as_ref();
        let schema = |field: fn(&crate::hosted::manifest::ConnectionManifest) -> &Value| {
            connection.map(field).cloned().unwrap_or_else(json_schema::<NoSettings>)
        };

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
        let question = ConnectionCheck { credential, settings, core: None };
        let answered: Option<JsonObject> = self.host.ask(self.label(), "check", &question).await?;
        answered.map(drop).ok_or_else(|| IntegrationError::Check.into())
    }

    async fn connect(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: UnsealedConnection,
    ) -> Result<PluginTurn> {
        let held = PluginConnection {
            id: connection.id,
            name: connection.name,
            credential: connection.credential,
            settings: connection.settings,
            bot_settings: connection.bot_settings,
            bots: Vec::new(),
            others: Vec::new(),
            updated_at: Some(connection.binding.connection_updated_at),
            assigned_at: Some(connection.binding.updated_at),
        };
        let context = plain_context(
            self.describe_bot(scope, &context.bot).await?,
            Some(self.describe_connection(scope.db(), held).await?),
        );
        self.open_or_explain(context).await
    }
}

impl ActionInfo for HostedPlugin {
    fn action_label(&self) -> Option<&'static str> {
        self.action().map(|action| action.label.as_str())
    }

    fn target_hint(&self) -> &'static str {
        self.action().map(|action| action.target_hint.as_str()).unwrap_or_default()
    }

    fn receipt(&self) -> Option<&'static Kind> {
        let receipt = self.action()?.receipt.as_deref()?;
        self.definition.kind(receipt).map(|declared| declared.kind)
    }
}

#[async_trait]
impl WorkflowAction for HostedPlugin {
    async fn accepts_target(&self, scope: &Scope, bot: &Bot, target: &str, title: &str) -> Result<bool> {
        let delivery = Delivery { target, text: PREVIEW.to_owned(), title };
        Ok(self.plan(scope, bot, delivery).await?.is_some())
    }

    async fn plan_action(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        invocation: &WorkflowInvocation,
        _source: Option<&Occurrence>,
    ) -> Result<Option<Occurrence>> {
        let delivery = Delivery { target, text: invocation.text(false)?, title: &invocation.title };
        self.plan(scope, bot, delivery).await
    }
}

impl HostedToken {
    async fn ask(&self, refused: Option<&SecretString>) -> Result<Option<TokenAnswer>> {
        let request = TokenRequest {
            context: self.context.clone(),
            server: self.server.clone(),
            refused: refused.map(|token| token.expose_secret().to_owned()),
        };
        self.host.ask(self.plugin, "token", &request).await
    }
}

#[async_trait]
impl TokenIssuer for HostedToken {
    async fn issue(&self) -> Result<SecretString> {
        let unreadable = || HostError::Unreadable { plugin: self.plugin.to_owned() };
        let token = self.ask(None).await?.and_then(|answer| answer.token);
        Ok(token.ok_or_else(unreadable)?.into())
    }

    async fn forget(&self, refused: &SecretString) {
        if let Err(error) = self.ask(Some(refused)).await {
            warn!(plugin = self.plugin, ?error, "a plugin didn't replace a refused token");
        }
    }
}

fn plain_context(bot: PluginBot, connection: Option<PluginConnection>) -> PluginContext {
    PluginContext {
        bot,
        connection,
        operation_id: None,
        origin: None,
        speaker_user_id: None,
        participants: Vec::new(),
        workspace: false,
        core: None,
    }
}
