mod account;
mod client;
mod errors;
mod events;
mod queries;
mod receipts;
mod routes;
mod schema;
mod settings;
mod setup;
mod target;
mod tools;
mod turn;

use std::sync::LazyLock;

use chrono::TimeDelta;
use include_dir::{Dir, include_dir};
use serde_json::json;
use tanuki::http::OpenApiRouter;
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::workflow::WorkflowDelivery;
use tanuki::schema::{Invalid, parse, validate};
use tanuki::services::{Deliveries, DeliveryCheck};
use tanuki::settings::from_env;
use tanuki::turn::ToolRequirements;

use crate::account::{GithubAccount, allowed};
use crate::client::GithubApi;
use crate::events::{CommentCreated, CommentRequested};
use crate::receipts::Receipts;
use crate::schema::{
    CommentInput, CommentPost, GithubBotSettings, GithubConnectionSettings, GithubCredential,
};
use crate::target::IssueReference;
use crate::tools::GithubTool;

pub use crate::settings::GithubSettings;

const NAME: &str = "github";
const COMMENT: (&str, &str) = ("add_issue_comment", "Comment on an issue or pull request.");
const REVIEW: (&str, &str) = ("pull_request_review_write", "Submit a review for a specific commit.");
const WRITES: [(&str, &str); 4] = [
    COMMENT,
    ("create_branch", "Create a branch under the bot prefix."),
    ("create_pull_request", "Open a pull request from a bot branch."),
    REVIEW,
];
const READS: [&str; 16] = [
    "get_file_contents",
    "get_commit",
    "list_commits",
    "list_branches",
    "list_tags",
    "list_releases",
    "get_release_by_tag",
    "get_latest_release",
    "get_tag",
    "issue_read",
    "list_issues",
    "pull_request_read",
    "list_pull_requests",
    "actions_get",
    "actions_list",
    "get_job_logs",
];

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin("github", roles(Integration, IntegrationAction))]
pub struct Github {
    settings: GithubSettings,
}

impl Github {
    pub fn new(settings: GithubSettings) -> Self {
        Self { settings }
    }
}

impl Load for Github {
    fn load() -> Result<Self> {
        Ok(Self::new(from_env("TANUKI_GITHUB_")?))
    }
}

#[async_trait]
impl Plugin for Github {
    fn permissions(&self) -> Vec<ToolPermission> {
        let mut permissions = GithubTool::permissions();
        permissions.extend(WRITES.map(|(tool, description)| write_permission(tool, description)));
        permissions.extend(READS.map(|tool| ToolPermission::upstream(NAME, tool, "").read_only()));
        permissions
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        validate(&self.settings)?;

        let turn_timeout = TimeDelta::seconds(starting.context.settings.turn_timeout.cast_signed());

        starting.supply(Arc::new(self.settings.clone()));
        starting.supply(Arc::new(GithubApi::new(&self.settings, turn_timeout)?));
        Ok(())
    }
}

#[async_trait]
impl Integration for Github {
    type Credential = GithubCredential;
    type Settings = GithubConnectionSettings;
    type BotSettings = GithubBotSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "GitHub, as the bot's own GitHub App: read code, issues and pull requests, create branches, \
        commit to the bot's branches, open pull requests, review and comment"
            .to_owned()
    }

    async fn check_connection(
        &self,
        credential: GithubCredential,
        settings: GithubConnectionSettings,
    ) -> Result {
        let api = GithubApi::new(&self.settings, TimeDelta::zero())?;
        api.find_installation(&credential, &settings.owner).await?;
        Ok(())
    }

    async fn integrate(
        &self,
        scope: &Scope,
        context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        if connection.settings.bot_id != context.bot.id {
            let reason = json!({ "reason": "This GitHub App belongs to a different bot." });
            return Ok(PluginTurn::default().instructions(PROMPTS.render("unavailable.md.j2", reason)?));
        }

        let account = GithubAccount::new(scope.get().await?, connection);
        turn::compose(&self.settings, Arc::new(account), &context.bot)
    }
}

impl ActionInfo for Github {
    fn action_label(&self) -> Option<&'static str> {
        Some("GitHub comment")
    }

    fn target_hint(&self) -> &'static str {
        "Paste an issue or pull request link, or enter owner/repository#123."
    }

    fn receipt(&self) -> Option<&'static Kind> {
        Some(CommentCreated::kind())
    }
}

#[async_trait]
impl IntegrationAction for Github {
    fn delivery_permission(&self) -> ToolPermission {
        write_permission(COMMENT.0, COMMENT.1)
    }

    async fn prepare(
        &self,
        _scope: &Scope,
        binding: BotConnectionVersion,
        settings: GithubConnectionSettings,
        bot_settings: GithubBotSettings,
        delivery: WorkflowDelivery,
    ) -> Result<Option<Occurrence>> {
        if settings.bot_id != binding.bot_id {
            return Ok(None);
        }

        let Some(issue) = IssueReference::parse(&delivery.target, self.settings.web())
            .filter(|issue| issue.owner.eq_ignore_ascii_case(&settings.owner))
        else {
            return Ok(None);
        };
        let IssueReference { repository, number, .. } = issue;

        if bot_settings.repositories.is_some_and(|allowed| !allowed.contains(&repository)) {
            return Ok(None);
        }

        let body = delivery.text.try_into().map_err(|reason: String| Invalid::new("body", reason))?;
        let draft = CommentPost { repository, number, body };
        Ok(Some(CommentRequested { binding, draft }.into_occurrence()))
    }
}

#[hooks]
impl Github {
    #[hook]
    async fn forget_setup(&self, bot: On<BotDeleted>, db: Db) -> Result {
        queries::delete_bot_setup(&db, bot.bot_id).await
    }

    #[hook(external_write)]
    async fn post_comment(
        &self,
        request: On<CommentRequested>,
        account: Dep<GithubAccount>,
        deliveries: Dep<dyn Deliveries>,
        events: EventSink,
    ) -> Result {
        let CommentPost { repository, number, body } = request.draft.clone();
        let comment = CommentInput {
            owner: account.connection.settings.owner.clone(),
            repo: repository,
            issue_number: number,
            body,
        };
        let check = DeliveryCheck {
            bot_id: request.binding.bot_id,
            plugin: NAME.to_owned(),
            binding: Some(request.binding.clone()),
            permission: self.delivery_permission(),
            arguments: serde_json::from_value(serde_json::to_value(comment)?)?,
            requirements: ToolRequirements {
                constraints: account.repository_rules(),
                ..ToolRequirements::default()
            },
        };

        let comment: CommentInput = parse(deliveries.require(check).await?.into())?;
        let posted = account.comment(&comment).await?;
        let receipts = Receipts {
            bot_id: request.binding.bot_id,
            connection_id: account.connection.id,
            web_url: self.settings.web().to_owned(),
        };

        events.emit(receipts.comment(comment, posted.id, posted.html_url)).await?;
        Ok(())
    }
}

fn write_permission(tool: &str, description: &str) -> ToolPermission {
    let mut permission = ToolPermission::upstream(NAME, tool, description);

    if tool == REVIEW.0 {
        permission.constraints = vec![allowed("method", ["create".to_owned()])];
    }

    permission
}
