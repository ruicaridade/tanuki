use std::collections::BTreeMap;

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::permission::Decision;
use tanuki::schema::text::text;

use crate::answers::Account;
use crate::catalog::{AppSlug, ToolKind, ToolSlug};

text!(pub UseCase(1..=1000));
text!(pub AccountName(1..=255));

#[schema]
pub struct AppRules {
    pub app: AppSlug,
    #[schemars(description = "What happens when the bot runs a tool that Composio marks as only reading")]
    pub reads: Decision,
    #[schemars(description = "What happens when the bot runs any other tool of the app")]
    pub writes: Decision,
    #[schemars(description = "Tools with a rule of their own")]
    pub tools: BTreeMap<ToolSlug, Decision>,
}

impl AppRules {
    pub fn is_usable(&self) -> bool {
        [self.reads, self.writes].iter().chain(self.tools.values()).any(|rule| *rule != Decision::Deny)
    }
}

#[schema]
pub struct AccountListItem {
    pub id: String,
    pub name: Option<String>,
}

impl From<Account> for AccountListItem {
    fn from(account: Account) -> Self {
        Self { id: account.id, name: account.alias }
    }
}

#[schema]
pub struct AppListItem {
    pub rules: AppRules,
    #[schemars(description = "Accounts that are signed in")]
    pub accounts: Vec<AccountListItem>,
    #[schemars(description = "Why the accounts couldn't be read")]
    pub problem: Option<String>,
}

#[schema]
pub struct AppList {
    pub apps: Vec<AppListItem>,
}

#[schema]
pub struct ToolSearch {
    #[schemars(
        description = "What the tool should do, in English, such as 'search emails by sender'. Leave out \
            names, addresses and other personal details."
    )]
    pub use_case: UseCase,
    #[schemars(description = "Only look in this app, such as 'gmail'")]
    pub app: Option<AppSlug>,
}

#[schema]
pub struct ToolListItem {
    pub tool: ToolSlug,
    pub app: AppSlug,
    pub description: String,
    pub kind: ToolKind,
    #[schemars(description = "Whether you may run it, need an owner's approval each time, or can't")]
    pub rule: Decision,
}

#[schema]
pub struct ToolMatches {
    pub tools: Vec<ToolListItem>,
}

#[schema]
pub struct ToolRead {
    #[schemars(description = "Name from composio_search_tools, such as 'GMAIL_FETCH_EMAILS'")]
    pub tool: ToolSlug,
}

#[schema]
pub struct ToolDetail {
    pub tool: ToolSlug,
    pub app: AppSlug,
    pub description: String,
    pub kind: ToolKind,
    #[schemars(description = "Whether you may run it, need an owner's approval each time, or can't")]
    pub rule: Decision,
    #[schemars(description = "JSON schema of the arguments that composio_run_tool takes for it")]
    #[schema(value_type = Object)]
    pub input_schema: JsonObject,
}

#[schema]
pub struct ToolRun {
    #[schemars(description = "Name from composio_search_tools, such as 'GMAIL_FETCH_EMAILS'")]
    pub tool: ToolSlug,
    #[schemars(description = "ID or name of the account to use, needed when the app has several")]
    pub account: Option<AccountName>,
    #[serde(default)]
    #[schemars(description = "Arguments that match the input_schema from composio_read_tool")]
    #[schema(value_type = Object)]
    pub arguments: JsonObject,
}

#[schema]
pub struct ResolvedRun {
    pub app: AppSlug,
    pub tool: ToolSlug,
    pub account: String,
    pub account_name: Option<String>,
    #[schema(value_type = Object)]
    pub arguments: JsonObject,
}

#[schema]
pub struct ToolRunDetail {
    pub tool: ToolSlug,
    pub account: String,
    #[schemars(description = "What the app answered, or the start of it as text when truncated")]
    pub result: Value,
    pub truncated: bool,
}

#[schema]
pub struct BotAppsDetail {
    pub apps: Vec<AppListItem>,
    #[schemars(description = "Apps that Composio says are connected and that have no rules yet")]
    pub suggested: Vec<AppSlug>,
    #[schemars(description = "Why Composio couldn't be reached")]
    pub problem: Option<String>,
    #[schemars(description = "Whether the caller can connect another account")]
    pub may_connect: bool,
}

#[schema]
pub struct SignInLink {
    pub url: String,
}
