mod access;
mod client;
mod errors;
mod events;
mod issues;
mod labels;
mod queries;
mod routes;
mod schema;
mod tools;
mod wire;

use std::sync::LazyLock;

use include_dir::{Dir, include_dir};
use regex::Regex;
use rust_embed::Embed;
use serde_json::json;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::queries::connection as connections;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::parse;
use tanuki::schema::permission::ArgumentRule;
use tanuki::schema::workflow::WorkflowDelivery;
use tanuki::services::{Deliveries, DeliveryCheck};
use tanuki::turn::{McpServer, ServerToken, ToolRequirements};

use crate::access::writable;
use crate::client::{LinearAccess, LinearApp, LinearClient, LinearScopes};
use crate::errors::LinearError;
use crate::events::{CommentCreated, CommentRequested};
use crate::issues::LinearIssues;
use crate::schema::{CommentCreate, LinearBotSettings, LinearCredential, LinearSettings, TeamKey};
use crate::tools::LinearTool;

pub use crate::client::Endpoints;

const NAME: &str = "linear";
const COMMENT: &str = "comment_on_linear_issue";
const READ_PREFIXES: [&str; 4] = ["get_", "list_", "search_", "extract_"];
const READS: [&str; 17] = [
    "get_issue",
    "list_issues",
    "list_comments",
    "get_project",
    "list_projects",
    "get_team",
    "list_teams",
    "list_cycles",
    "get_document",
    "list_documents",
    "search_documentation",
    "list_issue_statuses",
    "get_issue_status",
    "list_issue_labels",
    "list_project_labels",
    "get_user",
    "list_users",
];

static IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^([A-Z0-9_]{1,10})-[1-9][0-9]*$").expect("a valid pattern"));
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("linear", roles(DashboardFrontend, Integration, IntegrationAction))]
#[derive(Default)]
pub struct Linear {
    endpoints: Endpoints,
}

impl Linear {
    pub fn at(endpoints: Endpoints) -> Self {
        Self { endpoints }
    }
}

#[async_trait]
impl Plugin for Linear {
    fn permissions(&self) -> Vec<ToolPermission> {
        let mut permissions = LinearTool::permissions();
        permissions.extend(READS.map(|tool| ToolPermission::upstream(NAME, tool, "").read_only()));
        permissions
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(LinearClient::new(self.endpoints.clone())?));
        Ok(())
    }
}

#[async_trait]
impl Integration for Linear {
    type Credential = LinearCredential;
    type Settings = LinearSettings;
    type BotSettings = LinearBotSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "Linear issues, projects and comments, through a Linear OAuth app with client credentials \
        that acts as the bot"
            .to_owned()
    }

    async fn check_connection(&self, credential: LinearCredential, settings: LinearSettings) -> Result {
        let app = LinearApp {
            connection_id: Uuid::nil(),
            connection: NAME.to_owned(),
            client_id: settings.client_id,
            client_secret: credential.client_secret,
            scopes: if settings.read_only { LinearScopes::Read } else { LinearScopes::Write },
        };

        LinearClient::new(self.endpoints.clone())?.token(&app).await?;
        Ok(())
    }

    async fn integrate(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        let (db, settings) = (scope.db(), &connection.settings);
        let sharing = queries::list_connections_of_app(db, &settings.client_id, connection.id).await?;

        if let Some(other) = sharing.into_iter().next() {
            let reason = LinearError::SharedApp { connection: other }.to_string();
            let instructions = PROMPTS.render("unavailable.md.j2", json!({ "reason": reason }))?;
            return Ok(PluginTurn::default().instructions(instructions));
        }

        let mut shared_with = connections::list_connected_bot_names(db, connection.id).await?;
        shared_with.retain(|name| !settings.read_only && *name != context.bot.name);

        let write = !settings.read_only && shared_with.is_empty();
        let scopes = if write { LinearScopes::Write } else { LinearScopes::Read };
        let client: Dep<LinearClient> = scope.get().await?;
        let reader = Arc::new(LinearAccess::new(client.clone(), LinearApp::of(&connection, scopes)));
        let instructions = PROMPTS.render(
            "linear.md.j2",
            json!({
                "writable": write,
                "teams": connection.bot_settings.teams,
                "shared_with": shared_with,
            }),
        )?;
        let turn = PluginTurn::default().instructions(instructions).server(McpServer {
            token: ServerToken::Issued(reader.issue_token()),
            read_prefixes: READ_PREFIXES.map(str::to_owned).into(),
            ..McpServer::new(&self.endpoints.mcp, NAME)
        });

        if !write {
            return Ok(turn);
        }

        let core: Dep<Context> = scope.get().await?;
        Ok(offer_writes(turn, Arc::new(LinearIssues::new(client, connection, &context.bot, &core))))
    }
}

impl ActionInfo for Linear {
    fn action_label(&self) -> Option<&'static str> {
        Some("Linear comment")
    }

    fn target_hint(&self) -> &'static str {
        "Paste a Linear issue link or enter its identifier, for example ENG-123."
    }

    fn receipt(&self) -> Option<&'static Kind> {
        Some(CommentCreated::kind())
    }
}

#[async_trait]
impl IntegrationAction for Linear {
    fn delivery_permission(&self) -> ToolPermission {
        let mut tools = LinearTool::permissions().into_iter();
        tools.find(|tool| *tool.name == *COMMENT).expect("LinearTool comments on issues")
    }

    async fn prepare(
        &self,
        scope: &Scope,
        binding: BotConnectionVersion,
        settings: LinearSettings,
        bot_settings: LinearBotSettings,
        delivery: WorkflowDelivery,
    ) -> Result<Option<Occurrence>> {
        let issue = linked_issue(&delivery.target).unwrap_or(&delivery.target).to_uppercase();
        let Some(team) = IDENTIFIER.captures(&issue).map(|found| found[1].to_owned()) else {
            return Ok(None);
        };

        if bot_settings.teams.is_some_and(|teams| !teams.iter().any(|allowed| **allowed == *team))
            || !writable(scope.db(), &settings, binding.connection_id).await?
        {
            return Ok(None);
        }

        let draft: CommentCreate = parse(json!({ "issue": issue, "body": delivery.text }))?;
        Ok(Some(CommentRequested { binding, draft }.into_occurrence()))
    }
}

impl DashboardFrontend for Linear {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

#[hooks]
impl Linear {
    #[hook(external_write)]
    async fn post_comment(
        &self,
        request: On<CommentRequested>,
        issues: Dep<LinearIssues>,
        deliveries: Dep<dyn Deliveries>,
        context: HookContext,
    ) -> Result {
        let bot_id = request.binding.bot_id;
        let check = DeliveryCheck {
            bot_id,
            plugin: NAME.to_owned(),
            binding: Some(request.binding.clone()),
            permission: self.delivery_permission(),
            arguments: serde_json::from_value(serde_json::to_value(&request.draft)?)?,
            requirements: issues.clone().into_inner().on_allowed_team(),
        };

        let draft: CommentCreate = parse(deliveries.require(check).await?.into())?;
        let comment = issues.comment(draft, context.operation_id).await?;

        context.events.emit(CommentCreated::new(bot_id, issues.connection.id, comment)).await?;
        Ok(())
    }
}

fn offer_writes(turn: PluginTurn, issues: Arc<LinearIssues>) -> PluginTurn {
    let teams = issues.connection.bot_settings.teams.iter();
    let creation = ToolRequirements {
        constraints: teams.map(|teams| allowed("team", teams)).collect(),
        ..ToolRequirements::default()
    };

    let mut turn = turn.tool(Arc::new(LinearTool::new(issues.clone())));
    turn.requirements = [
        ("create_linear_issue", creation),
        ("update_linear_issue", issues.clone().on_allowed_team()),
        (COMMENT, issues.on_allowed_team()),
    ]
    .map(|(tool, needed)| (tool.to_owned(), needed))
    .into();
    turn
}

fn allowed(argument: &str, teams: &[TeamKey]) -> ArgumentRule {
    let values = teams.iter().map(TeamKey::to_string).collect();
    ArgumentRule { argument: argument.to_owned(), values: Some(values), prefix: None }
}

fn linked_issue(target: &str) -> Option<&str> {
    let (workspace, issue) = target.strip_prefix("https://linear.app/")?.split_once("/issue/")?;
    (!workspace.contains('/')).then(|| issue.split(['/', '?', '#']).next())?
}
