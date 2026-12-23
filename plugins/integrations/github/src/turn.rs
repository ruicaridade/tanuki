use std::collections::HashMap;

use serde_json::json;
use tanuki::prelude::*;
use tanuki::schema::permission::EnforcedValue;
use tanuki::turn::{InputModel, McpServer, ResourceRule, ServerToken, ToolRequirements};

use crate::account::{GithubAccount, GithubTokens, TokenAccess, allowed, prefixed};
use crate::receipts::Receipts;
use crate::schema::{BranchCreate, CommentInput, CommitChanges, PullRequestOpen, PullRequestReview};
use crate::settings::GithubSettings;
use crate::tools::GithubTool;
use crate::{NAME, PROMPTS, READS, WRITES};

pub fn compose(settings: &GithubSettings, account: Arc<GithubAccount>, bot: &Bot) -> Result<PluginTurn> {
    let choices = &account.connection.bot_settings;
    let prefix = match &choices.branch_prefix {
        Some(prefix) => prefix.to_string(),
        None => format!("{}/", bot.name),
    };
    let instructions = PROMPTS.render(
        "github.md.j2",
        json!({
            "owner": account.connection.settings.owner,
            "repositories": choices.repositories,
            "prefix": prefix,
            "draft_only": choices.draft_only,
            "approvals": choices.approvals,
        }),
    )?;

    let mut turn =
        PluginTurn::default().tool(Arc::new(GithubTool::new(account.clone()))).instructions(instructions);
    turn.requirements = requirements(settings, &account, bot, &prefix);

    if let Some(url) = &settings.mcp_url {
        turn = turn.server(reader(url, settings, &account)).server(writer(url, &account));
    }

    Ok(turn)
}

fn reader(url: &str, settings: &GithubSettings, account: &Arc<GithubAccount>) -> McpServer {
    McpServer {
        token: issued(account, TokenAccess::Read),
        headers: vec![
            ("X-MCP-Readonly".to_owned(), "true".to_owned()),
            ("X-MCP-Toolsets".to_owned(), settings.mcp_toolsets.clone()),
        ],
        constraints: account.repository_rules(),
        tools: Some(READS.map(|tool| format!("{NAME}_{tool}")).into()),
        ..McpServer::new(url, NAME)
    }
}

fn writer(url: &str, account: &Arc<GithubAccount>) -> McpServer {
    let tools = WRITES.map(|(tool, _)| tool);

    McpServer {
        token: issued(account, TokenAccess::Write),
        headers: vec![("X-MCP-Tools".to_owned(), tools.join(","))],
        tools: Some(tools.map(|tool| format!("{NAME}_{tool}")).into()),
        ..McpServer::new(url, NAME)
    }
}

fn issued(account: &Arc<GithubAccount>, access: TokenAccess) -> ServerToken {
    ServerToken::Issued(Arc::new(GithubTokens { account: account.clone(), access }))
}

fn requirements(
    settings: &GithubSettings,
    account: &Arc<GithubAccount>,
    bot: &Bot,
    prefix: &str,
) -> HashMap<String, ToolRequirements> {
    let choices = &account.connection.bot_settings;
    let receipts =
        Receipts { bot_id: bot.id, connection_id: account.connection.id, web_url: settings.web().to_owned() };
    let within = |extra: Option<_>| account.repository_rules().into_iter().chain(extra).collect();
    let events = ["COMMENT", "REQUEST_CHANGES"].into_iter().chain(choices.approvals.then_some("APPROVE"));
    let draft = choices.draft_only.then(|| ("draft".to_owned(), EnforcedValue::Flag(true)));
    let repositories = account.clone();

    let tools = [
        (
            "add_issue_comment",
            ToolRequirements {
                input: Some(InputModel::of::<CommentInput>()),
                constraints: within(None),
                receipt: receipts.with(Receipts::commented),
                ..ToolRequirements::default()
            },
        ),
        (
            "create_branch",
            ToolRequirements {
                input: Some(InputModel::of::<BranchCreate>()),
                constraints: within(Some(prefixed("branch", prefix))),
                ..ToolRequirements::default()
            },
        ),
        (
            "create_commit_on_branch",
            ToolRequirements {
                input: Some(InputModel::of::<CommitChanges>()),
                constraints: within(Some(prefixed("branch", prefix))),
                resource: Some(ResourceRule {
                    argument: "repo".to_owned(),
                    lookup: Arc::new(move |repository| {
                        let account = repositories.clone();
                        Box::pin(async move { account.default_branch(repository).await })
                    }),
                    values: None,
                    different_from: Some("branch".to_owned()),
                }),
                ..ToolRequirements::default()
            },
        ),
        (
            "create_pull_request",
            ToolRequirements {
                input: Some(InputModel::of::<PullRequestOpen>()),
                constraints: within(Some(prefixed("head", prefix))),
                enforced: draft.into_iter().collect(),
                receipt: receipts.with(Receipts::opened),
                ..ToolRequirements::default()
            },
        ),
        (
            "pull_request_review_write",
            ToolRequirements {
                input: Some(InputModel::of::<PullRequestReview>()),
                constraints: within(Some(allowed("event", events.map(str::to_owned)))),
                receipt: receipts.with(Receipts::reviewed),
                ..ToolRequirements::default()
            },
        ),
    ];

    tools.into_iter().map(|(tool, required)| (format!("{NAME}_{tool}"), required)).collect()
}
