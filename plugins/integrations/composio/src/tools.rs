use std::collections::BTreeSet;

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::permission::Decision;
use tanuki::tool::ResolvedCall;

use crate::answers::{Account, ToolSchema};
use crate::apps::list_apps;
use crate::catalog::{AppSlug, CatalogTool, ToolSlug};
use crate::client::ComposioApi;
use crate::errors::ComposioError;
use crate::rules::Rules;
use crate::schema::{
    AccountName, AppList, ResolvedRun, ToolDetail, ToolListItem, ToolMatches, ToolRead, ToolRun,
    ToolRunDetail, ToolSearch,
};

const DESCRIPTION_LIMIT: usize = 500;
const MATCH_LIMIT: usize = 20;
const SCHEMA_LIMIT: usize = 60_000;
const ARGUMENTS_LIMIT: usize = 100_000;
const RESULT_LIMIT: usize = 60_000;

pub struct ComposioTool {
    api: ComposioApi,
}

#[tools("composio")]
impl ComposioTool {
    pub fn new(api: ComposioApi) -> Self {
        Self { api }
    }

    #[tool(
        "List the apps you may use through Composio, with your rules and the signed-in accounts of each.",
        read_only
    )]
    async fn composio_list_apps(&self, context: &ToolContext) -> Result<AppList> {
        let rules = Rules::read(context.events.db(), context.bot.id).await?;
        Ok(AppList { apps: list_apps(&self.api, rules.usable_apps()).await })
    }

    #[tool(
        "Find tools of connected apps by what they do. Each match says whether you may run it. Read a \
        match with composio_read_tool before you run it.",
        read_only
    )]
    async fn composio_search_tools(&self, search: ToolSearch, context: &ToolContext) -> Result<ToolMatches> {
        let ToolSearch { use_case, app } = search;
        let wanted = match &app {
            Some(app) => format!("{} in {app}", use_case.as_str()),
            None => use_case.into_inner(),
        };
        let mut found = self.api.search(&wanted).await?;
        let rules = Rules::read(context.events.db(), context.bot.id).await?;

        let primary = found.results.iter().flat_map(|result| &result.primary_tool_slugs);
        let related = found.results.iter().flat_map(|result| &result.related_tool_slugs);
        let ranked: Vec<String> = primary.chain(related).cloned().collect();
        let mut seen = BTreeSet::new();
        let schemas = ranked.iter().filter_map(|slug| found.tool_schemas.remove(slug));

        let tools = schemas.filter_map(|schema| {
            let tool = schema.catalogued()?;
            let is_wanted = app.as_ref().is_none_or(|app| *app == tool.app) && !tool.is_blocked();

            (is_wanted && seen.insert(tool.slug.clone())).then(|| ToolListItem {
                rule: rules.decide(&tool),
                description: schema.description.chars().take(DESCRIPTION_LIMIT).collect(),
                kind: tool.kind,
                app: tool.app,
                tool: tool.slug,
            })
        });
        Ok(ToolMatches { tools: tools.take(MATCH_LIMIT).collect() })
    }

    #[tool("Read what a tool of a connected app does and which arguments it takes.", read_only)]
    async fn composio_read_tool(&self, wanted: ToolRead, context: &ToolContext) -> Result<ToolDetail> {
        let (schema, tool) = self.find(&wanted.tool).await?;
        let rules = Rules::read(context.events.db(), context.bot.id).await?;

        if serde_json::to_string(&schema.input_schema)?.chars().count() > SCHEMA_LIMIT {
            return Err(ComposioError::TooLarge { what: "tool's schema", limit: SCHEMA_LIMIT }.into());
        }

        Ok(ToolDetail {
            rule: rules.decide(&tool),
            description: schema.description,
            kind: tool.kind,
            app: tool.app,
            tool: tool.slug,
            input_schema: schema.input_schema,
        })
    }

    #[tool(
        "Run one tool of a connected app. The bot's owner decides which apps and tools you may run and \
        which wait for approval.",
        input = ToolRun,
        resolves = resolve_run
    )]
    async fn composio_run_tool(&self, run: ResolvedRun) -> Result<ToolRunDetail> {
        let ResolvedRun { tool, account, arguments, .. } = run;
        let found = self.api.run(&tool, &account, &arguments).await?;
        let text = found.response.to_string();
        let is_long = text.chars().count() > RESULT_LIMIT;
        let result =
            if is_long { Value::String(text.chars().take(RESULT_LIMIT).collect()) } else { found.response };

        Ok(ToolRunDetail { tool, account, result, truncated: is_long || found.is_partial })
    }

    async fn resolve_run(&self, context: &ToolContext, run: ToolRun) -> Result<ResolvedCall> {
        let ToolRun { tool: slug, account, arguments } = run;

        if serde_json::to_string(&arguments)?.chars().count() > ARGUMENTS_LIMIT {
            return Err(ComposioError::TooLarge { what: "arguments", limit: ARGUMENTS_LIMIT }.into());
        }

        let (_, tool) = self.find(&slug).await?;
        let rules = Rules::read(context.events.db(), context.bot.id).await?;
        let permission = tool.permission();

        let account = if rules.decide(&tool) == Decision::Deny {
            Account::unchecked(account.map(AccountName::into_inner).unwrap_or_default())
        } else {
            choose_account(&tool.app, self.api.accounts(&tool.app).await?, account.as_ref())?
        };
        let resolved = ResolvedRun {
            app: tool.app,
            tool: tool.slug,
            account: account.id,
            account_name: account.alias,
            arguments,
        };

        ResolvedCall::new(permission, &resolved)
    }

    async fn find(&self, slug: &ToolSlug) -> Result<(ToolSchema, CatalogTool)> {
        let schema = self.api.schema(slug).await?;
        let tool = schema.catalogued().ok_or_else(|| ComposioError::UnknownTool { tool: slug.clone() })?;

        if tool.is_blocked() {
            return Err(ComposioError::Blocked { tool: tool.slug }.into());
        }

        Ok((schema, tool))
    }
}

fn choose_account(
    app: &AppSlug,
    mut accounts: Vec<Account>,
    wanted: Option<&AccountName>,
) -> Result<Account, ComposioError> {
    if accounts.is_empty() {
        return Err(ComposioError::NotConnected { app: app.clone() });
    }

    let labels = accounts.iter().map(Account::label).collect::<Vec<_>>().join(", ");

    if let Some(wanted) = wanted {
        accounts.retain(|account| account.is_named(wanted.as_str()));
    }

    match (<[Account; 1]>::try_from(accounts), wanted) {
        (Ok([account]), _) => Ok(account),
        (Err(found), Some(wanted)) if found.is_empty() => Err(ComposioError::AccountUnknown {
            app: app.clone(),
            account: wanted.to_string(),
            accounts: labels,
        }),
        (Err(_), _) => Err(ComposioError::AccountNeeded { app: app.clone(), accounts: labels }),
    }
}
