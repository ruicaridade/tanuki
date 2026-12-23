mod client;
mod details;
mod errors;
mod events;
mod issues;
mod queries;
mod schema;
mod tools;
mod webhook;
mod wire;

use std::sync::LazyLock;

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use garde::Validate;
use include_dir::{Dir, include_dir};
use rust_embed::Embed;
use serde::Deserialize;
use serde_json::json;
use tanuki::http::read_body;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::queries::connection as connections;
use tanuki::schema::parse;
use tanuki::schema::subscription::{
    ConditionValue, SubscriptionCondition, SubscriptionCreate, SubscriptionOperator,
};
use tanuki::settings::{from_env, json};
use tanuki::tool::ToolSpec;

use crate::client::SentryApi;
use crate::events::IssueRegressed;
use crate::issues::SentryIssues;
use crate::schema::{SentryBotSettings, SentryConnectionSettings, SentryCredential};
use crate::tools::{SentryReadTool, SentryWriteTool};

pub use crate::schema::SentryWebhook;

const NAME: &str = "sentry";
const DELIVERY_BYTES: usize = 2_097_152;
const UNCONFIGURED: &str = "Configure the Sentry regression webhook and connect this bot.";

static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin("sentry", roles(DashboardFrontend, EventSource, Integration, Observer))]
#[derive(Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct Sentry {
    #[serde(default, deserialize_with = "json")]
    #[garde(dive)]
    webhook: Option<SentryWebhook>,
}

impl Sentry {
    pub fn new(webhook: Option<SentryWebhook>) -> Self {
        Self { webhook }
    }
}

impl Load for Sentry {
    fn load() -> Result<Self> {
        from_env("TANUKI_SENTRY_")
    }
}

#[async_trait]
impl Plugin for Sentry {
    fn permissions(&self) -> Vec<ToolPermission> {
        [SentryReadTool::permissions(), SentryWriteTool::permissions()].concat()
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        vec![SentryReadTool::declared()]
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(SentryApi::new()?));
        Ok(())
    }
}

#[async_trait]
impl Integration for Sentry {
    type Credential = SentryCredential;
    type Settings = SentryConnectionSettings;
    type BotSettings = SentryBotSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "Sentry: find errors and read their stack traces, tags and breadcrumbs".to_owned()
    }

    fn credential_bound_fields(&self) -> &'static [&'static str] {
        &["base_url"]
    }

    async fn check_connection(
        &self,
        credential: SentryCredential,
        settings: SentryConnectionSettings,
    ) -> Result {
        SentryApi::new()?.connect(credential, &settings).list_projects().await?;
        Ok(())
    }

    async fn integrate(
        &self,
        scope: &Scope,
        _: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        let api: Dep<SentryApi> = scope.get().await?;
        let ActiveConnection { id, credential, settings, bot_settings, .. } = connection;
        let organization = settings.organization.to_string();
        let instructions = PROMPTS.render(
            "sentry.md.j2",
            json!({
                "organization": organization,
                "projects": bot_settings.projects,
                "read_only": settings.read_only,
                "webhook": self.webhook.as_ref().is_some_and(|webhook| *webhook.organization == organization),
            }),
        )?;

        let issues = Arc::new(SentryIssues::new(api.connect(credential, &settings), bot_settings));
        let turn = PluginTurn::default()
            .instructions(instructions)
            .tool(Arc::new(SentryReadTool::new(issues.clone())));

        if settings.read_only {
            return Ok(turn);
        }

        let turn = turn.tool(Arc::new(SentryWriteTool::new(issues.clone(), id, organization)));
        let in_allowed_project = issues.in_allowed_project();
        Ok(SentryWriteTool::permissions()
            .into_iter()
            .fold(turn, |turn, tool| turn.require(tool.name, in_allowed_project.clone())))
    }
}

#[async_trait]
impl EventSource for Sentry {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let Some(webhook) = &self.webhook else {
            return Ok(Ingress { response: StatusCode::NOT_FOUND.into_response(), events: Vec::new() });
        };

        let (parts, body) = request.into_parts();
        let body = read_body(body, DELIVERY_BYTES).await?;
        let signature = header(&parts.headers, "sentry-hook-signature");
        let resource = header(&parts.headers, "sentry-hook-resource");
        let events = webhook.receive(scope.db(), &body, signature, resource).await?;

        Ok(Ingress { response: StatusCode::OK.into_response(), events })
    }
}

#[async_trait]
impl Observer for Sentry {
    fn offers_signal(&self, event_type: &str) -> bool {
        self.webhook.is_some() && event_type == IssueRegressed::kind().name
    }

    fn supports_external_delivery(&self) -> bool {
        true
    }

    async fn refuses(&self, scope: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        let assigned = connections::find_bot_connection(scope.db(), bot.id, NAME).await?;
        let offered = self.offers_signal(&draft.event_type);
        let (Some(webhook), Some(assigned), true) = (&self.webhook, assigned, offered) else {
            return Ok(Some(UNCONFIGURED.to_owned()));
        };
        let settings: SentryConnectionSettings = parse(assigned.connection_settings.0.into())?;
        let bot_settings: SentryBotSettings = parse(assigned.settings.0.into())?;

        if settings.organization != webhook.organization {
            return Ok(Some("The webhook and connection must use the same organization.".to_owned()));
        }

        let mut conditions = draft.filter.conditions.iter();
        let refusal = conditions.find_map(|condition| mismatch(condition, &settings, &bot_settings, bot));
        Ok(refusal.map(str::to_owned))
    }
}

impl DashboardFrontend for Sentry {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default()
}

fn mismatch(
    condition: &SubscriptionCondition,
    settings: &SentryConnectionSettings,
    bot_settings: &SentryBotSettings,
    bot: &Bot,
) -> Option<&'static str> {
    let value = match &condition.value {
        Some(ConditionValue::Text(text)) => text.as_str(),
        _ => "",
    };

    if condition.operator != SubscriptionOperator::Equals {
        return None;
    }

    match condition.field.as_str() {
        "organization" if value != settings.organization.as_str() => {
            Some("Choose the connected Sentry organization.")
        }
        "project" if !bot_settings.allows(value) => Some("Choose a project available to this bot."),
        "bot_id" if value != bot.id.to_string() => {
            Some("Sentry regression events belong to the connected bot.")
        }
        _ => None,
    }
}
