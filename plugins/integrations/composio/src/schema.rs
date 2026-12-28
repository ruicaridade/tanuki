use std::collections::BTreeMap;

use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tanuki_plugin::protocol::ToolDecision;

use crate::answers::Account;
use crate::catalog::{AppSlug, ToolKind, ToolSlug};
use crate::text::text;

text!(UseCase(1..=1000));
text!(AccountName(1..=255));

#[derive(Serialize)]
pub struct AppRules {
    pub app: AppSlug,
    pub reads: ToolDecision,
    pub writes: ToolDecision,
    pub tools: BTreeMap<ToolSlug, ToolDecision>,
}

impl AppRules {
    pub fn is_usable(&self) -> bool {
        [self.reads, self.writes].iter().chain(self.tools.values()).any(|rule| *rule != ToolDecision::Deny)
    }
}

#[derive(Serialize)]
pub struct AccountListItem {
    pub id: String,
    pub name: Option<String>,
}

impl From<Account> for AccountListItem {
    fn from(account: Account) -> Self {
        Self { id: account.id, name: account.alias }
    }
}

#[derive(Serialize)]
pub struct AppListItem {
    pub rules: AppRules,
    pub accounts: Vec<AccountListItem>,
    pub problem: Option<String>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
pub struct NoInput {}

#[derive(Serialize)]
pub struct AppList {
    pub apps: Vec<AppListItem>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct ToolSearch {
    #[schemars(
        description = "What the tool should do, in English, such as 'search emails by sender'. Leave out \
            names, addresses and other personal details."
    )]
    pub use_case: UseCase,
    #[schemars(description = "Only look in this app, such as 'gmail'")]
    pub app: Option<AppSlug>,
}

#[derive(Serialize)]
pub struct ToolListItem {
    pub tool: ToolSlug,
    pub app: AppSlug,
    pub description: String,
    pub kind: ToolKind,
    pub rule: ToolDecision,
}

#[derive(Serialize)]
pub struct ToolMatches {
    pub tools: Vec<ToolListItem>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct ToolRead {
    #[schemars(description = "Name from composio_search_tools, such as 'GMAIL_FETCH_EMAILS'")]
    pub tool: ToolSlug,
}

#[derive(Serialize)]
pub struct ToolDetail {
    pub tool: ToolSlug,
    pub app: AppSlug,
    pub description: String,
    pub kind: ToolKind,
    pub rule: ToolDecision,
    pub input_schema: Map<String, Value>,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct ToolRun {
    #[schemars(description = "Name from composio_search_tools, such as 'GMAIL_FETCH_EMAILS'")]
    pub tool: ToolSlug,
    #[schemars(description = "ID or name of the account to use, needed when the app has several")]
    pub account: Option<AccountName>,
    #[serde(default)]
    #[schemars(description = "Arguments that match the input_schema from composio_read_tool")]
    pub arguments: Map<String, Value>,
}

#[derive(Deserialize, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct ResolvedRun {
    pub app: AppSlug,
    pub tool: ToolSlug,
    pub account: String,
    pub account_name: Option<String>,
    pub arguments: Map<String, Value>,
}

#[derive(Serialize)]
pub struct ToolRunDetail {
    pub tool: ToolSlug,
    pub account: String,
    pub result: Value,
    pub truncated: bool,
}

#[derive(Serialize)]
pub struct BotAppsDetail {
    pub apps: Vec<AppListItem>,
    pub suggested: Vec<AppSlug>,
    pub problem: Option<String>,
    pub may_connect: bool,
}

#[derive(Serialize)]
pub struct SignInLink {
    pub url: String,
}
