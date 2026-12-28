use std::collections::BTreeMap;

use tanuki_plugin::protocol::{PluginContext, PluginPermission, ToolDecision};
use tanuki_plugin::{Core, Result};
use uuid::Uuid;

use crate::catalog::{AppSlug, CatalogTool, Rule, ToolSlug, read_name, read_rule, write_rule};
use crate::schema::AppRules;

pub struct Rules {
    core: Core,
    bot_id: Uuid,
}

impl Rules {
    pub fn new(core: Core, bot_id: Uuid) -> Self {
        Self { core, bot_id }
    }

    pub fn of(context: &PluginContext) -> Result<Self> {
        Ok(Self::new(Core::of(context)?, context.bot.id))
    }

    pub async fn decide(&self, tool: &CatalogTool) -> Result<ToolDecision> {
        let decisions = self.decide_all([tool]).await?;
        Ok(decisions.first().copied().unwrap_or(ToolDecision::Deny))
    }

    pub async fn decide_all(
        &self,
        tools: impl IntoIterator<Item = &CatalogTool>,
    ) -> Result<Vec<ToolDecision>> {
        let permissions: Vec<_> = tools.into_iter().map(CatalogTool::permission).collect();
        self.core.decide_tools(self.bot_id, &permissions).await
    }

    pub async fn apps(&self) -> Result<Vec<AppRules>> {
        let granted = self.core.list_tool_grants(self.bot_id).await?;
        let mut ruled: BTreeMap<AppSlug, BTreeMap<ToolSlug, String>> = BTreeMap::new();

        for name in granted {
            let Some((app, rule)) = read_name(&name) else {
                continue;
            };
            let tools = ruled.entry(app).or_default();

            if let Rule::Tool(slug) = rule {
                tools.insert(slug, name);
            }
        }

        let names: Vec<_> = ruled
            .iter()
            .flat_map(|(app, tools)| {
                [read_rule(app), write_rule(app)].into_iter().chain(tools.values().cloned())
            })
            .collect();
        let decisions = self.decide_names(names).await?;
        let decision = |name: &str| decisions.get(name).copied().unwrap_or(ToolDecision::Deny);

        let apps = ruled.into_iter().map(|(app, tools)| AppRules {
            reads: decision(&read_rule(&app)),
            writes: decision(&write_rule(&app)),
            tools: tools.into_iter().map(|(slug, name)| (slug, decision(&name))).collect(),
            app,
        });
        Ok(apps.collect())
    }

    pub async fn usable_apps(&self) -> Result<Vec<AppRules>> {
        Ok(self.apps().await?.into_iter().filter(AppRules::is_usable).collect())
    }

    async fn decide_names(&self, names: Vec<String>) -> Result<BTreeMap<String, ToolDecision>> {
        if names.is_empty() {
            return Ok(BTreeMap::new());
        }

        let named = |name: &String| PluginPermission {
            name: name.clone(),
            description: String::new(),
            external_write: true,
            read_only: false,
            group: None,
        };
        let permissions: Vec<_> = names.iter().map(named).collect();
        let decisions = self.core.decide_tools(self.bot_id, &permissions).await?;
        Ok(names.into_iter().zip(decisions).collect())
    }
}
