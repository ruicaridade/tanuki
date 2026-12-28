mod account;
mod client;
mod errors;
mod queries;
mod receipts;
mod routes;
mod schema;
mod settings;
mod setup;
mod target;
mod text;
mod tools;
mod upstream;

use std::collections::BTreeMap;
use std::sync::{PoisonError, RwLock};

use futures::join;
use serde_json::{Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    ConnectionCheck, DeliveryAnswer, DeliveryRequest, HookCall, PluginContext, PluginEvent, PluginFailure,
    ResolvedTool, TurnOffer, WebAnswer, WebRequest,
};
use tanuki_plugin::{
    Core, Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, database, parse, render,
};
use tokio::sync::OnceCell;

use crate::account::{GithubAccount, TokenAccess};
use crate::client::GithubApi;
use crate::errors::{GithubError, SetupError};
use crate::schema::{
    Assignment, CommentInput, CommentRequested, GithubConnectionSettings, GithubCredential, JsonObject, held,
    normalized,
};
use crate::setup::SetupService;
use crate::target::IssueReference;
use crate::tools::{COMMENT, COMMENTED, COMMIT, GithubTools};
use crate::upstream::Upstream;

pub use crate::settings::GithubSettings;

const NAME: &str = "github";
const CONNECTED: &str = include_str!("../prompts/github.md.j2");
const UNAVAILABLE: &str = include_str!("../prompts/unavailable.md.j2");
const WRITES: [&str; 3] = ["create_branch", "create_pull_request", "pull_request_review_write"];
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

pub struct Github {
    settings: GithubSettings,
    api: GithubApi,
    db: OnceCell<PgPool>,
    reads: RwLock<BTreeMap<String, Tool>>,
}

impl Github {
    pub fn new(settings: GithubSettings) -> Result<Self> {
        let api = GithubApi::new(&settings)?;
        Ok(Self { settings, api, db: OnceCell::new(), reads: RwLock::default() })
    }

    pub fn load() -> Result<Self> {
        Self::new(GithubSettings::load()?)
    }

    async fn db(&self) -> Result<PgPool> {
        self.db.get_or_try_init(async || database()).await.cloned()
    }

    async fn discover(&self, account: &GithubAccount) -> Vec<String> {
        let upstream = Upstream { api: &self.api, settings: &self.settings, account };
        let (reads, writes) = join!(
            upstream.discover(TokenAccess::Read, &READS),
            upstream.discover(TokenAccess::Write, &WRITES),
        );
        let offered = reads.iter().chain(&writes).map(|tool| tool.name.to_string()).collect();

        let mut known = self.reads.write().unwrap_or_else(PoisonError::into_inner);
        known.extend(reads.into_iter().map(|tool| (tool.name.to_string(), tool)));
        offered
    }

    async fn post_comment(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        let CommentRequested { binding, draft } = parse(Value::Object(call.event.data))?;
        let core = Core::from(call.core);
        let bot = core.find_bot(binding.bot_id).await.map_err(unsent)?;
        let held = core.bot_connection(binding.bot_id).await.map_err(unsent)?;
        let held = held.filter(|held| held.id == binding.connection_id);
        let (Some(bot), Some(held)) = (bot, held) else {
            return Err(GithubError::Changed.into());
        };

        let account = GithubAccount::read(&bot, &held)?.ok_or(GithubError::OtherBot)?;
        let tools = GithubTools { api: &self.api, settings: &self.settings, account: &account };
        let requested = json!({
            "binding": binding,
            "tool": COMMENT,
            "arguments": {
                "owner": account.assignment.settings.owner,
                "repo": draft.repository,
                "issue_number": draft.number,
                "body": draft.body,
            },
        });
        let arguments = core.ask("deliveries/require", &requested).await.map_err(unsent)?;
        let arguments = tools.allowed(COMMENT, arguments).await?;
        let (_, created) = tools.post_comment(&parse(arguments.into())?).await?;

        Ok(vec![PluginEvent {
            event_type: COMMENTED.to_owned(),
            data: created.as_object().cloned().unwrap_or_default(),
            bot_id: Some(binding.bot_id),
            connection_id: Some(held.id),
            ..PluginEvent::default()
        }])
    }
}

#[async_trait]
impl Plugin for Github {
    fn tools(&self) -> Vec<Tool> {
        let reads = self.reads.read().unwrap_or_else(PoisonError::into_inner);
        tools::list().into_iter().chain(reads.values().cloned()).collect()
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let Some(account) = GithubAccount::of(&context)? else {
            let reason = json!({ "reason": GithubError::OtherBot.to_string() });
            return Ok(TurnOffer {
                instructions: Some(render(UNAVAILABLE, reason)?),
                tools: Some(Vec::new()),
                servers: Vec::new(),
            });
        };

        let Assignment { settings, bot_settings, branch_prefix, .. } = &account.assignment;
        let instructions = render(
            CONNECTED,
            json!({
                "owner": settings.owner,
                "repositories": bot_settings.repositories,
                "prefix": branch_prefix,
                "draft_only": bot_settings.draft_only,
                "approvals": bot_settings.approvals,
            }),
        )?;
        let mut tools = self.discover(&account).await;
        tools.extend([COMMENT, COMMIT].map(str::to_owned));

        Ok(TurnOffer { instructions: Some(instructions), tools: Some(tools), servers: Vec::new() })
    }

    async fn resolve(&self, call: ToolCall) -> Result<Option<ResolvedTool>> {
        let account = GithubAccount::of(&call.context)?.ok_or(GithubError::OtherBot)?;
        let tools = GithubTools { api: &self.api, settings: &self.settings, account: &account };
        let arguments = tools.allowed(&call.name, call.arguments).await?;
        Ok(Some(ResolvedTool { permission: None, arguments }))
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        let account = GithubAccount::of(&call.context)?.ok_or(GithubError::OtherBot)?;
        GithubTools { api: &self.api, settings: &self.settings, account: &account }.call(call).await
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential: GithubCredential = parse(Value::Object(connection.credential))?;
        let settings: GithubConnectionSettings = parse(Value::Object(connection.settings))?;

        self.api.find_installation(&credential, &settings.owner).await?;
        Ok(())
    }

    async fn deliver(&self, delivery: DeliveryRequest) -> Result<DeliveryAnswer> {
        let context = &delivery.context;
        let nowhere = Ok(DeliveryAnswer::default());
        let Some(assignment) = Assignment::read(&context.bot, held(context)?)? else {
            return nowhere;
        };
        let owner = &assignment.settings.owner;
        let issue = IssueReference::parse(&delivery.target, self.settings.web())
            .filter(|issue| issue.owner.eq_ignore_ascii_case(owner) && assignment.allows(&issue.repository));
        let Some(IssueReference { repository, number, .. }) = issue else {
            return nowhere;
        };

        let (_, arguments) = normalized::<CommentInput>(JsonObject::from_iter([
            ("owner".to_owned(), json!(owner)),
            ("repo".to_owned(), json!(repository)),
            ("issue_number".to_owned(), number.into()),
            ("body".to_owned(), delivery.text.into()),
        ]))?;
        Ok(DeliveryAnswer { arguments: Some(arguments) })
    }

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        match call.hook.as_str() {
            "forget_setup" => {
                let bot_id = call.event.data.get("bot_id").and_then(Value::as_str);
                let bot_id = bot_id.and_then(|id| id.parse().ok());
                let bot_id = bot_id.ok_or_else(|| Refusal::permanent("the event names no bot"))?;

                queries::delete_bot_setup(&self.db().await?, bot_id).await.map_err(SetupError::stored)?;
                Ok(Vec::new())
            }
            "post_comment" => self.post_comment(call).await,
            name => Err(Refusal::refused(format!("no hook is named {name:?}"))),
        }
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        let setups = SetupService {
            core: request.core.clone().into(),
            db: self.db().await?,
            api: &self.api,
            settings: &self.settings,
        };
        routes::answer(setups, &request).await
    }
}

fn upstream_name(tool: &str) -> Option<&str> {
    tool.strip_prefix(NAME)?.strip_prefix('_')
}

fn unsent(Refusal(failure): Refusal) -> Refusal {
    Refusal(PluginFailure { unwritten: true, ..failure })
}
