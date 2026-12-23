use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use tanuki::Result;
use tanuki::db::Db;
use tanuki::event::Occurrence;
use tanuki::events::HookFailed;
use tanuki::hooks::{Hook, HookError, HookSource, Owner, declared_by};
use tanuki::plugin::PluginRegistry;
use tanuki::schema::hook::HookRun;
use tanuki::scope::Container;

use crate::engine::{PARALLEL, SERIAL};

pub const SUBSCRIPTION_PREFIX: &str = "subscription:";
const NAME_LENGTH: usize = 200;

pub struct HookRegistry {
    declared: Vec<Hook>,
    names: HashMap<String, usize>,
    sources: Vec<Arc<dyn HookSource>>,
    plugins: Arc<PluginRegistry>,
}

impl HookRegistry {
    pub fn new(
        owners: Vec<Arc<dyn Owner>>,
        sources: Vec<Arc<dyn HookSource>>,
        plugins: Arc<PluginRegistry>,
    ) -> Result<Self> {
        let mut registry =
            Self { declared: Vec::new(), names: HashMap::new(), sources, plugins: plugins.clone() };
        let mut seen = HashSet::new();

        for owner in owners {
            registry.declare(&*owner, declared_by(owner.clone()), &mut seen)?;
        }

        for plugin in plugins.plugins() {
            registry.declare(&**plugin, declared_by(plugin.clone()), &mut seen)?;
        }

        Ok(registry)
    }

    fn declare(&mut self, owner: &dyn Owner, hooks: Vec<Hook>, seen: &mut HashSet<String>) -> Result {
        let name = owner.name();

        if !seen.insert(name.to_owned()) {
            return refuse(format!("hooks named {name:?} are already registered"));
        }

        for hook in hooks {
            let local = hook.name.strip_prefix(name).unwrap_or(&hook.name);
            let previous = owner.previous_names().iter().map(|previous| format!("{previous}{local}"));
            let known: Vec<_> = [hook.name.clone()].into_iter().chain(previous).collect();

            if hook.name.len() > NAME_LENGTH || hook.name.starts_with(SUBSCRIPTION_PREFIX) {
                return refuse(format!("{:?} isn't a valid hook name", hook.name));
            }

            for alias in known {
                if self.names.insert(alias.clone(), self.declared.len()).is_some() {
                    return refuse(format!("two hooks are named {alias:?}"));
                }
            }

            self.declared.push(hook);
        }

        Ok(())
    }

    pub fn check(&self, container: &Container) -> Result {
        self.declared.iter().try_for_each(|hook| container.check(&hook.needs))
    }

    pub async fn matching(&self, db: &Db, event: &Occurrence) -> Result<Vec<HookRun>> {
        let failed = event.on::<HookFailed>().map(|failure| failure.hook.clone());
        let mut matched: Vec<Hook> =
            self.declared.iter().filter(|hook| hook.matches(event)).cloned().collect();

        for source in self.sources() {
            matched.extend(source.matching(db, event).await?);
        }

        Ok(matched
            .into_iter()
            .filter(|hook| Some(&hook.name) != failed.as_ref())
            .map(|hook| run_for(&hook, event))
            .collect())
    }

    pub fn resolve(&self, name: &str) -> Option<Hook> {
        match self.names.get(name) {
            Some(position) => Some(self.declared[*position].clone().renamed(name)),
            None => self.sources().find_map(|source| source.resolve(name)),
        }
    }

    fn sources(&self) -> impl Iterator<Item = &dyn HookSource> {
        let offered = self.plugins.plugins().iter().filter_map(|plugin| plugin.hook_source());
        self.sources.iter().map(|source| &**source).chain(offered)
    }
}

pub fn queue_of(hook: &Hook) -> &'static str {
    hook.queue.unwrap_or(if hook.is_partitioned() { SERIAL } else { PARALLEL })
}

fn run_for(hook: &Hook, event: &Occurrence) -> HookRun {
    HookRun {
        hook: hook.name.clone(),
        queue: queue_of(hook).to_owned(),
        partition: hook.partition(event),
        priority: hook.priority(event),
    }
}

fn refuse(reason: String) -> Result {
    Err(HookError::Registration(reason).into())
}
