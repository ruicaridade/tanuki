use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use secrecy::ExposeSecret;

use crate::error::Result;
use crate::event::{Kind, Registered};
use crate::events::{Conversational, TimedTrigger};
use crate::hooks::{HookedEvent, declared_by};
use crate::plugin::{
    Computers, ConnectedPlugin, IdentitySource, Observer, Plugin, PluginError, Runtime, Sandbox, TurnSource,
};
use crate::schema::permission::ToolPermission;
use crate::schema::skill::SkillScope;
use crate::schema::subscription::SubscriptionTypeListItem;
use crate::tool::CORE;

#[derive(Default)]
pub struct PluginRegistry {
    plugins: Vec<Arc<dyn Plugin>>,
    kinds: BTreeMap<&'static str, &'static Kind>,
    owners: HashMap<&'static str, String>,
    handled: HashMap<&'static str, String>,
    permissions: BTreeMap<String, (String, ToolPermission)>,
    bot_tools: BTreeMap<&'static str, &'static str>,
}

impl PluginRegistry {
    pub fn new(plugins: Vec<Arc<dyn Plugin>>) -> Result<Self> {
        let mut registry = Self::default();
        registry.add_events(CORE, None)?;

        for plugin in plugins {
            registry.register(plugin)?;
        }

        Ok(registry)
    }

    fn register(&mut self, plugin: Arc<dyn Plugin>) -> Result {
        let name = plugin.name().to_owned();
        let refuse = |reason: String| Err(PluginError::registration(reason).into());

        if name == CORE {
            return refuse(format!("the name {name:?} belongs to Core"));
        }

        if self.find(&name).is_some() {
            return refuse(format!("a plugin named {name:?} is already registered"));
        }

        for (role, other) in [
            ("a sandbox", plugin.sandbox().and_then(|_| self.having(|one| one.sandbox().is_some()))),
            ("computers", plugin.computers().and_then(|_| self.having(|one| one.computers().is_some()))),
        ] {
            if let Some(other) = other {
                return refuse(format!("plugin {name:?} provides {role}, but {other:?} already does"));
            }
        }

        let tokens: Vec<_> = self
            .runtimes()
            .chain(plugin.runtime())
            .flat_map(|runtime| runtime.worker_tokens())
            .map(|token| token.expose_secret().to_owned())
            .collect();

        if tokens.iter().collect::<HashSet<_>>().len() != tokens.len() {
            return refuse("Each worker pool needs its own credential".to_owned());
        }

        if plugin.skills().iter().any(|skills| skills.scope == SkillScope::Connected)
            && plugin.integration().is_none()
        {
            return refuse(format!("only an integration offers skills to connected bots, not {name:?}"));
        }

        self.add_events(plugin.crate_name(), Some(&name))?;

        for kind in plugin.events() {
            self.add_event(kind, Some(&name))?;
        }

        self.add_handled(&plugin)?;
        self.check_receipts(&plugin)?;
        check_posting(&plugin)?;

        for permission in plugin.permissions() {
            let tool = permission.name.to_string();

            if self.permissions.insert(tool.clone(), (name.clone(), permission)).is_some() {
                return refuse(format!("two plugins declare the tool {tool:?}"));
            }
        }

        for (tool, description) in plugin.bot_tools() {
            if self.bot_tools.insert(tool, description).is_some() {
                return refuse(format!("two plugins offer a bot tool named {tool:?}"));
            }
        }

        self.plugins.push(plugin);
        Ok(())
    }

    fn having(&self, role: impl Fn(&Arc<dyn Plugin>) -> bool) -> Option<&str> {
        self.plugins.iter().find(|plugin| role(plugin)).map(|plugin| plugin.name())
    }

    fn add_events(&mut self, crate_name: &str, owner: Option<&str>) -> Result {
        let kinds =
            inventory::iter::<Registered>().map(|found| found.0).filter(|kind| kind.crate_name == crate_name);

        for kind in kinds {
            self.add_event(kind, owner)?;
        }

        Ok(())
    }

    fn add_event(&mut self, kind: &'static Kind, owner: Option<&str>) -> Result {
        if let Some(known) = self.kinds.insert(kind.name, kind)
            && !std::ptr::eq(known, kind)
        {
            return Err(PluginError::registration(format!("duplicate event type {:?}", kind.name)).into());
        }

        if let Some(owner) = owner {
            self.owners.entry(kind.name).or_insert_with(|| owner.to_owned());
        }

        Ok(())
    }

    fn add_handled(&mut self, plugin: &Arc<dyn Plugin>) -> Result {
        let name = plugin.name();
        let hooked: HashSet<_> =
            declared_by(plugin.clone()).into_iter().filter_map(|hook| hook.event).collect();

        for kind in plugin.handles() {
            if let Some(other) = self.handled.insert(kind.name, name.to_owned()) {
                let reason = format!("plugin {other:?} already handles {:?}", kind.name);
                return Err(PluginError::registration(reason).into());
            }

            let named = HookedEvent::Named(kind.name.to_owned());

            if !hooked.contains(&HookedEvent::Type((kind.type_id)())) && !hooked.contains(&named) {
                let reason = format!("plugin {name:?} needs a hook for {:?}", kind.name);
                return Err(PluginError::registration(reason).into());
            }
        }

        Ok(())
    }

    fn check_receipts(&self, plugin: &Arc<dyn Plugin>) -> Result {
        let receipts = [
            plugin.workflow_action().and_then(|action| action.receipt()),
            plugin.reply_channel().and_then(|channel| channel.receipt()),
        ];

        for kind in receipts.into_iter().flatten() {
            if self.owner(kind.name) != Some(plugin.name()) {
                let reason = format!("plugin {:?} must own its receipt {:?}", plugin.name(), kind.name);
                return Err(PluginError::registration(reason).into());
            }
        }

        Ok(())
    }

    pub fn plugins(&self) -> &[Arc<dyn Plugin>] {
        &self.plugins
    }

    pub fn find(&self, name: &str) -> Option<&Arc<dyn Plugin>> {
        self.plugins.iter().find(|plugin| plugin.name() == name)
    }

    pub fn kind(&self, event_type: &str) -> Option<&'static Kind> {
        self.kinds.get(event_type).copied()
    }

    pub fn kinds(&self) -> impl Iterator<Item = &'static Kind> {
        self.kinds.values().copied()
    }

    pub fn owner(&self, event_type: &str) -> Option<&str> {
        self.owners.get(event_type).map(String::as_str)
    }

    pub fn handled(&self, event_type: &str) -> bool {
        self.handled.contains_key(event_type)
    }

    pub fn permission(&self, tool: &str) -> Option<(String, ToolPermission)> {
        self.declared(tool).cloned().or_else(|| self.open_permission(tool))
    }

    pub fn declared(&self, tool: &str) -> Option<&(String, ToolPermission)> {
        self.permissions.get(tool)
    }

    fn open_permission(&self, tool: &str) -> Option<(String, ToolPermission)> {
        let (plugin, _) = tool.split_once('.')?;
        let permission = self.find(plugin)?.open_permission(tool)?;
        (*permission.name == *tool).then(|| (plugin.to_owned(), permission))
    }

    pub fn permissions(&self) -> impl Iterator<Item = &(String, ToolPermission)> {
        self.permissions.values()
    }

    pub fn approvals_path(&self, bot: &str) -> Option<String> {
        self.plugins.iter().find_map(|plugin| {
            let page = plugin.router_host()?.approvals_path(bot)?;
            Some(format!("/plugins/{}/{page}", plugin.name()))
        })
    }

    pub fn bot_tab_path(&self, bot: &str, owner: &str) -> Option<String> {
        self.plugins.iter().find_map(|plugin| {
            let page = plugin.router_host()?.bot_tab_path(bot, owner)?;
            Some(format!("/plugins/{}/{page}", plugin.name()))
        })
    }

    pub fn bot_tools(&self) -> &BTreeMap<&'static str, &'static str> {
        &self.bot_tools
    }

    pub fn runtimes(&self) -> impl Iterator<Item = &dyn Runtime> {
        self.plugins.iter().filter_map(|plugin| plugin.runtime())
    }

    pub fn sandbox(&self) -> Option<&dyn Sandbox> {
        self.plugins.iter().find_map(|plugin| plugin.sandbox())
    }

    pub fn computers(&self) -> Option<&dyn Computers> {
        self.plugins.iter().find_map(|plugin| plugin.computers())
    }

    pub fn identity_sources(&self) -> impl Iterator<Item = &dyn IdentitySource> {
        self.plugins.iter().filter_map(|plugin| plugin.identity_source())
    }

    pub fn integrations(&self) -> impl Iterator<Item = &dyn ConnectedPlugin> {
        self.plugins.iter().filter_map(|plugin| plugin.integration())
    }

    pub fn integration(&self, name: &str) -> Option<&dyn ConnectedPlugin> {
        self.find(name)?.integration()
    }

    pub fn turn_source(&self, name: &str) -> Option<&dyn TurnSource> {
        self.find(name)?.turn_source()
    }

    pub fn observer(&self, event_type: &str) -> Option<&dyn Observer> {
        self.find(self.owner(event_type)?)?.observer()
    }

    pub fn timed_trigger(&self) -> Option<&'static Kind> {
        self.kinds().find(|kind| kind.is::<dyn TimedTrigger>())
    }

    pub fn is_internal(&self, source: Option<&str>) -> bool {
        source.and_then(|name| self.turn_source(name)).is_some_and(TurnSource::internal)
    }

    pub fn internal_types(&self) -> Vec<&'static str> {
        self.kinds()
            .filter(|kind| kind.is::<dyn Conversational>() && self.is_internal(self.owner(kind.name)))
            .map(|kind| kind.name)
            .collect()
    }

    pub fn subscribable_types(&self) -> Vec<SubscriptionTypeListItem> {
        self.kinds()
            .filter(|kind| kind.is::<dyn Conversational>() && self.observer(kind.name).is_some())
            .filter_map(|kind| {
                Some(SubscriptionTypeListItem {
                    event_type: kind.name.to_owned(),
                    plugin: self.owner(kind.name)?.to_owned(),
                    fields: kind.fields(),
                })
            })
            .collect()
    }
}

fn check_posting(plugin: &Arc<dyn Plugin>) -> Result {
    let Some(channels) = plugin.channels() else {
        return Ok(());
    };
    let declared = plugin.permissions();

    for permission in channels.posting().permissions() {
        if !declared.contains(&permission) {
            let reason =
                format!("plugin {:?} must declare its permission {:?}", plugin.name(), permission.name);
            return Err(PluginError::registration(reason).into());
        }
    }

    Ok(())
}
