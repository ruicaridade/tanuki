use tanuki::prelude::*;
use tanuki::queries::{connection as connections, control as controls};
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::control::ControlUpdate;
use tanuki::schema::permission::Decision;

use crate::NAME;
use crate::catalog::{self, AppSlug, CatalogTool, read_rule, write_rule};
use crate::schema::AppRules;

pub struct Rules {
    policy: ControlUpdate,
    binding: Option<BotConnectionVersion>,
}

impl Rules {
    pub async fn read(db: &Db, bot_id: Uuid) -> Result<Self> {
        let control = controls::find_control(db, bot_id).await?;
        let assigned = connections::find_bot_connection(db, bot_id, NAME).await?;

        Ok(Self {
            policy: control.map(|control| control.policy()).unwrap_or_default(),
            binding: assigned.map(|assigned| assigned.version()),
        })
    }

    pub fn decide(&self, tool: &CatalogTool) -> Decision {
        self.policy.decide(Some(NAME), &tool.permission(), self.binding.as_ref())
    }

    pub fn apps(&self) -> Vec<AppRules> {
        catalog::ruled_apps(&self.policy).into_iter().map(|app| self.app(app)).collect()
    }

    pub fn usable_apps(&self) -> Vec<AppRules> {
        self.apps().into_iter().filter(AppRules::is_usable).collect()
    }

    fn app(&self, app: AppSlug) -> AppRules {
        let decision = |name| self.policy.decision(Some(NAME), name, self.binding.as_ref());
        let grants = self.policy.tool_grants.iter().filter(|grant| &*grant.plugin == NAME);
        let tools = grants.filter_map(|grant| match catalog::read_name(&grant.tool)? {
            (found, catalog::Rule::Tool(slug)) if found == app => Some((slug, decision(&grant.tool))),
            _ => None,
        });

        AppRules {
            reads: decision(&read_rule(&app)),
            writes: decision(&write_rule(&app)),
            tools: tools.collect(),
            app,
        }
    }
}
