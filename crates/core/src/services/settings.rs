use tanuki::prelude::*;
use tanuki::schema::connection::PluginName;
use tanuki::schema::mcp::{McpDeployment, McpToolDeclaration};
use tanuki::schema::settings::{
    Limit, LimitsDetail, LimitsPatch, McpServerDetail, McpServerLookup, McpServerUpdate, PluginListItem,
    RestartState, SettingsDetail, SettingsSection,
};
use tanuki::turn::{McpServer, ServerToken};

use crate::additions::{Additions, Chosen};
use crate::limits::Limits;
use crate::mcp;
use crate::queries::settings as queries;
use crate::restart::Restart;

#[derive(Debug, thiserror::Error, Failure)]
pub enum SettingsError {
    #[error("{name} is set outside the app, so it can't change here")]
    #[failure(status = CONFLICT, name = "SettingLockedError")]
    Locked { name: String },
    #[error("this Tanuki has no plugin named '{name}'")]
    #[failure(status = NOT_FOUND, name = "PluginNotLinkedError")]
    UnknownPlugin { name: PluginName },
    #[error("there's no MCP server named '{name}'")]
    #[failure(status = NOT_FOUND, name = "McpServerNotFoundError")]
    UnknownServer { name: PluginName },
    #[error("the name '{name}' is taken")]
    #[failure(status = CONFLICT, name = "McpServerExistsError")]
    Taken { name: PluginName },
    #[error("{reason}")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "PluginUnusableError")]
    Unusable { reason: String },
}

#[derive(Service)]
pub struct SettingsService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
    additions: Dep<Additions>,
    restart: Dep<Restart>,
}

impl SettingsService {
    pub async fn detail(&self) -> Result<SettingsDetail> {
        let chosen = Chosen::read(&self.db, &self.additions.fixed).await?;
        let fixed = &self.additions.fixed;

        let plugins = self.additions.catalog.optional().into_iter().map(|name| {
            let locked = fixed.plugins.contains(name);
            let enabled = locked || chosen.plugins.iter().any(|plugin| plugin == name);
            PluginListItem { name: name.to_owned(), enabled, locked }
        });
        let fixed_servers = fixed.mcp_servers.iter().cloned();
        let mcp_servers = fixed_servers.map(|deployment| McpServerDetail { deployment, locked: true }).chain(
            chosen
                .mcp_servers
                .iter()
                .cloned()
                .map(|deployment| McpServerDetail { deployment, locked: false }),
        );

        let restart = if self.restart.is_requested() {
            RestartState::Restarting
        } else if chosen == self.additions.chosen {
            RestartState::Current
        } else {
            RestartState::Needed
        };

        Ok(SettingsDetail {
            limits: self.limits().await?,
            plugins: plugins.collect(),
            mcp_servers: mcp_servers.collect(),
            restart,
            problems: self.additions.problems.clone(),
        })
    }

    pub async fn update_limits(&self, changes: LimitsPatch, changed_by: Uuid) -> Result {
        let locked = self.locked_limits();
        let changed = [
            (Limit::BotsPerPerson, changes.bots_per_person.is_some()),
            (Limit::DefaultHourlyRequests, changes.default_hourly_requests.is_some()),
            (Limit::DefaultDailyUsd, changes.default_daily_usd.is_some()),
            (Limit::DailyUsd, changes.daily_usd.is_some()),
        ];

        if let Some((limit, _)) = changed.iter().find(|(limit, changed)| *changed && locked.contains(limit)) {
            return Err(SettingsError::Locked { name: limit.to_string() }.into());
        }

        let mut stored = queries::get_limits_for_update(&self.db).await?;
        let whole = |limit: u32| i32::try_from(limit).unwrap_or(i32::MAX);
        stored.bots_per_person = changes.bots_per_person.map(whole).or(stored.bots_per_person);
        stored.default_hourly_requests =
            changes.default_hourly_requests.map(whole).or(stored.default_hourly_requests);
        stored.default_daily_usd = changes.default_daily_usd.or(stored.default_daily_usd);
        stored.daily_usd = changes.daily_usd.unwrap_or(stored.daily_usd);

        queries::update_limits(&self.db, &stored).await?;
        self.announce(SettingsSection::Limits, changed_by).await
    }

    pub async fn update_plugin(&self, name: &PluginName, enabled: bool, changed_by: Uuid) -> Result {
        if !self.additions.catalog.optional().contains(&**name) {
            return Err(SettingsError::UnknownPlugin { name: name.clone() }.into());
        }

        self.require_unlocked(name)?;

        let changed = if enabled {
            queries::create_added_plugin(&self.db, name).await?
        } else {
            queries::delete_added_plugin(&self.db, name).await?
        };

        if enabled {
            self.require_usable(Some(name)).await?;
        }

        if changed { self.announce(SettingsSection::Plugins, changed_by).await } else { Ok(()) }
    }

    pub async fn create_mcp_server(&self, deployment: McpDeployment, changed_by: Uuid) -> Result {
        let name = &deployment.name;

        if self.additions.catalog.is_known(name)
            || self.additions.fixed.plugins.contains(&**name)
            || !queries::create_added_mcp_server(&self.db, &deployment).await?
        {
            return Err(SettingsError::Taken { name: name.clone() }.into());
        }

        self.require_usable(None).await?;
        self.announce(SettingsSection::McpServers, changed_by).await
    }

    pub async fn update_mcp_server(
        &self,
        name: PluginName,
        update: McpServerUpdate,
        changed_by: Uuid,
    ) -> Result {
        self.require_unlocked(&name)?;
        let deployment = McpDeployment { name, url: update.url, tools: update.tools };

        if !queries::update_added_mcp_server(&self.db, &deployment).await? {
            return Err(SettingsError::UnknownServer { name: deployment.name }.into());
        }

        self.require_usable(None).await?;
        self.announce(SettingsSection::McpServers, changed_by).await
    }

    pub async fn delete_mcp_server(&self, name: PluginName, changed_by: Uuid) -> Result {
        self.require_unlocked(&name)?;

        if !queries::delete_added_mcp_server(&self.db, &name).await? {
            return Err(SettingsError::UnknownServer { name }.into());
        }

        self.announce(SettingsSection::McpServers, changed_by).await
    }

    pub async fn list_upstream_tools(lookup: McpServerLookup) -> Result<Vec<McpToolDeclaration>> {
        let token = lookup.token.map_or(ServerToken::None, ServerToken::Fixed);
        mcp::survey(&McpServer { token, ..McpServer::new(lookup.url, &*lookup.name) }).await
    }

    async fn limits(&self) -> Result<LimitsDetail> {
        let limits = Limits::read(&self.db, &self.context.settings).await?;

        Ok(LimitsDetail {
            bots_per_person: limits.bots_per_person,
            default_hourly_requests: limits.default_hourly_requests.get(),
            default_daily_usd: limits.default_daily_usd,
            daily_usd: limits.daily_usd,
            locked: self.locked_limits(),
        })
    }

    fn locked_limits(&self) -> Vec<Limit> {
        let settings = &self.context.settings;
        let set = [
            (Limit::BotsPerPerson, settings.bots_per_person.is_some()),
            (Limit::DefaultHourlyRequests, settings.default_hourly_requests.is_some()),
            (Limit::DefaultDailyUsd, settings.default_daily_usd.is_some()),
            (Limit::DailyUsd, settings.daily_usd.is_some()),
        ];
        set.into_iter().filter_map(|(limit, set)| set.then_some(limit)).collect()
    }

    fn require_unlocked(&self, name: &PluginName) -> Result {
        if self.additions.fixed.plugins.contains(&**name) {
            return Err(SettingsError::Locked { name: name.to_string() }.into());
        }

        Ok(())
    }

    async fn require_usable(&self, added: Option<&PluginName>) -> Result {
        let fixed = &self.additions.fixed;

        if let Some(name) = added
            && let Err(error) = self.additions.catalog.load(name)
        {
            return Err(SettingsError::Unusable { reason: format!("{name} can't run: {error}") }.into());
        }

        let (wanted, _) = Chosen::read(&self.db, fixed).await?.load(&self.additions.catalog);
        let running = self.context.registry.plugins().iter();
        let kept = running.filter(|plugin| fixed.plugins.contains(plugin.name())).cloned();

        PluginRegistry::new(kept.chain(wanted).collect())
            .map(drop)
            .map_err(|error| SettingsError::Unusable { reason: error.to_string() }.into())
    }

    async fn announce(&self, section: SettingsSection, changed_by: Uuid) -> Result {
        self.events.emit(SettingsChanged { section, changed_by }).await?;
        Ok(())
    }
}
