use std::collections::BTreeSet;

use serde_json::{Map, Value};
use tanuki_plugin::protocol::{ResolvedTool, ToolDecision};
use tanuki_plugin::{Refusal, Result, Tool, ToolAnswer, ToolCall, tool};

use crate::answers::{Account, ToolSchema};
use crate::apps::list_apps;
use crate::catalog::{AppSlug, CatalogTool, ToolKind, ToolSlug};
use crate::client::ComposioApi;
use crate::errors::ComposioError;
use crate::rules::Rules;
use crate::schema::{
    AccountName, AppList, NoInput, ResolvedRun, ToolDetail, ToolListItem, ToolMatches, ToolRead, ToolRun,
    ToolRunDetail, ToolSearch,
};

const LIST_APPS: &str = "composio_list_apps";
const SEARCH_TOOLS: &str = "composio_search_tools";
const READ_TOOL: &str = "composio_read_tool";
const RUN_TOOL: &str = "composio_run_tool";

const DESCRIPTION_LIMIT: usize = 500;
const MATCH_LIMIT: usize = 20;
const SCHEMA_LIMIT: usize = 60_000;
const ARGUMENTS_LIMIT: usize = 100_000;
const RESULT_LIMIT: usize = 60_000;

pub fn list() -> Vec<Tool> {
    vec![
        tool::<NoInput>(
            LIST_APPS,
            "List the apps you may use through Composio, with your rules and the signed-in accounts of each.",
        ),
        tool::<ToolSearch>(
            SEARCH_TOOLS,
            "Find tools of connected apps by what they do. Each match says whether you may run it. Read a \
            match with composio_read_tool before you run it.",
        ),
        tool::<ToolRead>(READ_TOOL, "Read what a tool of a connected app does and which arguments it takes."),
        tool::<ToolRun>(
            RUN_TOOL,
            "Run one tool of a connected app. The bot's owner decides which apps and tools you may run and \
            which wait for approval.",
        ),
    ]
}

pub struct ComposioTools {
    api: ComposioApi,
    rules: Rules,
}

impl ComposioTools {
    pub fn new(api: ComposioApi, rules: Rules) -> Self {
        Self { api, rules }
    }

    pub async fn call(&self, call: &ToolCall) -> Result<ToolAnswer> {
        match call.name.as_str() {
            LIST_APPS => {
                call.read::<NoInput>()?;
                ToolAnswer::new(&self.list_apps().await?)
            }
            SEARCH_TOOLS => ToolAnswer::new(&self.search_tools(call.read()?).await?),
            READ_TOOL => ToolAnswer::new(&self.read_tool(call.read()?).await?),
            RUN_TOOL => ToolAnswer::new(&self.run_tool(call.read()?).await?),
            name => Err(Refusal::refused(format!("no tool is named {name:?}"))),
        }
    }

    pub async fn resolve(&self, call: &ToolCall) -> Result<Option<ResolvedTool>> {
        match call.name.as_str() {
            RUN_TOOL => self.resolve_run(call.read()?).await.map(Some),
            _ => Ok(None),
        }
    }

    async fn list_apps(&self) -> Result<AppList> {
        Ok(AppList { apps: list_apps(&self.api, self.rules.usable_apps().await?).await })
    }

    async fn search_tools(&self, search: ToolSearch) -> Result<ToolMatches> {
        let ToolSearch { use_case, app } = search;
        let wanted = match &app {
            Some(app) => format!("{use_case} in {app}"),
            None => use_case.into(),
        };
        let mut found = self.api.search(&wanted).await?;

        let primary = found.results.iter().flat_map(|result| &result.primary_tool_slugs);
        let related = found.results.iter().flat_map(|result| &result.related_tool_slugs);
        let ranked: Vec<String> = primary.chain(related).cloned().collect();
        let mut seen = BTreeSet::new();
        let schemas = ranked.iter().filter_map(|slug| found.tool_schemas.remove(slug));

        let matches = schemas.filter_map(|schema| {
            let tool = schema.catalogued()?;
            let is_wanted = app.as_ref().is_none_or(|app| *app == tool.app) && !tool.is_blocked();
            (is_wanted && seen.insert(tool.slug.clone())).then_some((tool, schema.description))
        });
        let matches: Vec<_> = matches.take(MATCH_LIMIT).collect();

        if matches.is_empty() {
            return Ok(ToolMatches { tools: Vec::new() });
        }

        let rules = self.rules.decide_all(matches.iter().map(|(tool, _)| tool)).await?;
        let tools = matches.into_iter().zip(rules).map(|((tool, description), rule)| ToolListItem {
            rule,
            description: description.chars().take(DESCRIPTION_LIMIT).collect(),
            kind: tool.kind,
            app: tool.app,
            tool: tool.slug,
        });
        Ok(ToolMatches { tools: tools.collect() })
    }

    async fn read_tool(&self, wanted: ToolRead) -> Result<ToolDetail> {
        let (schema, tool) = self.find(&wanted.tool).await?;

        if length(&schema.input_schema)? > SCHEMA_LIMIT {
            return Err(ComposioError::TooLarge { what: "tool's schema", limit: SCHEMA_LIMIT }.into());
        }

        Ok(ToolDetail {
            rule: self.rules.decide(&tool).await?,
            description: schema.description,
            kind: tool.kind,
            app: tool.app,
            tool: tool.slug,
            input_schema: schema.input_schema,
        })
    }

    async fn run_tool(&self, run: ResolvedRun) -> Result<ToolRunDetail> {
        let ResolvedRun { app, tool, account, arguments, .. } = run;

        if (CatalogTool { app, slug: tool.clone(), kind: ToolKind::Unmarked }).is_blocked() {
            return Err(ComposioError::Blocked { tool }.into());
        }

        let found = self.api.run(&tool, &account, &arguments).await?;
        let text = found.response.to_string();
        let is_long = text.chars().count() > RESULT_LIMIT;
        let result =
            if is_long { Value::String(text.chars().take(RESULT_LIMIT).collect()) } else { found.response };

        Ok(ToolRunDetail { tool, account, result, truncated: is_long || found.is_partial })
    }

    async fn resolve_run(&self, run: ToolRun) -> Result<ResolvedTool> {
        let ToolRun { tool: slug, account, arguments } = run;

        if length(&arguments)? > ARGUMENTS_LIMIT {
            return Err(ComposioError::TooLarge { what: "arguments", limit: ARGUMENTS_LIMIT }.into());
        }

        let (_, tool) = self.find(&slug).await?;
        let permission = tool.permission();

        let account = if self.rules.decide(&tool).await? == ToolDecision::Deny {
            Account::unchecked(account.map(Into::into).unwrap_or_default())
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

        let Value::Object(arguments) = serde_json::to_value(resolved).map_err(Refusal::permanent)? else {
            return Err(Refusal::permanent("the arguments aren't an object"));
        };
        Ok(ResolvedTool { permission: Some(permission), arguments })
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

fn length(value: &Map<String, Value>) -> Result<usize> {
    Ok(serde_json::to_string(value).map_err(Refusal::permanent)?.chars().count())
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
        accounts.retain(|account| account.is_named(wanted));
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
