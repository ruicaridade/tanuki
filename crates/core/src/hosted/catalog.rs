use std::collections::{BTreeMap, BTreeSet};
use std::env::var;
use std::path::{Path, PathBuf};

use sqlx::PgPool;
use tanuki::plugin::{linked, load, optional};
use tanuki::prelude::*;
use tanuki::settings::Settings;
use tanuki::tracing::info;
use tokio::fs;

use crate::folder::is_hidden;
use crate::hosted::access::Access;
use crate::hosted::database::{PluginDatabase, PluginDatabaseError};
use crate::hosted::definition::{Definition, ManifestError};
use crate::hosted::host::{Host, HostError, Program};
use crate::hosted::plugin::HostedPlugin;

const PLUGINS: &str = "plugins";
const DATABASE_URL: &str = "DATABASE_URL";

#[derive(Default)]
pub struct Catalog {
    hosted: BTreeMap<&'static str, &'static Definition>,
    host: Option<Host>,
    databases: BTreeMap<&'static str, PluginDatabase>,
}

impl Catalog {
    pub async fn read(settings: &Settings) -> Result<Self> {
        let own = settings.folder.as_ref().map(|folder| folder.join(PLUGINS));
        let mut hosted = BTreeMap::new();

        for folder in settings.bundled_plugins.iter().chain(&own) {
            for definition in read_definitions(folder, Some(folder) == own.as_ref()).await? {
                let name = definition.name();

                if linked().contains(name) || hosted.insert(name, definition).is_some() {
                    let reason = format!("two plugins are named {name:?}");
                    return Err(PluginError::registration(reason).into());
                }
            }
        }

        let host = match (&settings.plugin_host_url, &settings.plugin_host_token) {
            (Some(url), Some(token)) => Some(Host {
                url: url.clone(),
                token: token.clone(),
                access: Arc::new(Access::new(settings, token)?),
            }),
            _ => None,
        };
        let mut databases = BTreeMap::new();

        for name in hosted.values().filter(|found| found.migrator.is_some()).map(|found| found.name()) {
            if settings.secret_key.is_some() {
                databases.insert(name, PluginDatabase::new(settings, name)?);
            }
        }

        Ok(Self { hosted, host, databases })
    }

    pub fn is_known(&self, name: &str) -> bool {
        self.hosted.contains_key(name) || linked().contains(name)
    }

    pub fn optional(&self) -> BTreeSet<&'static str> {
        self.hosted.keys().copied().chain(optional()).collect()
    }

    pub fn load(&self, name: &str) -> Result<Arc<dyn Plugin>> {
        let Some(definition) = self.hosted.get(name) else {
            return load(name);
        };

        let host = self.host.as_ref().ok_or_else(|| HostError::Missing { plugin: name.to_owned() })?;
        let program = Program::new(definition.name(), host, self.read_environment(definition)?)?;
        Ok(Arc::new(HostedPlugin::new(definition, Arc::new(program))))
    }

    pub async fn migrate(&self, pool: &PgPool, wanted: &BTreeSet<String>) -> Result {
        let plugins: BTreeSet<_> = self.hosted.keys().copied().chain(linked()).collect();

        for definition in self.hosted.values() {
            let Some(migrator) = definition.migrator else {
                continue;
            };
            let plugin = definition.name();
            let migrated = match self.require_database(plugin) {
                Ok(database) => database.migrate(pool, migrator, &plugins).await,
                Err(error) => Err(error),
            };

            match migrated {
                Ok(()) => info!(plugin, "migrations applied"),
                Err(error) if error.is::<PluginDatabaseError>() && !wanted.contains(plugin) => {
                    info!(plugin, %error, "left out the migrations of a plugin that nobody uses");
                }
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }

    fn require_database(&self, plugin: &'static str) -> Result<&PluginDatabase> {
        let missing = || PluginDatabaseError::KeyMissing { plugin: plugin.to_owned() };
        Ok(self.databases.get(plugin).ok_or_else(missing)?)
    }

    fn read_environment(&self, definition: &Definition) -> Result<BTreeMap<String, String>> {
        let read = |name: &String| Some((name.clone(), var(name).ok().filter(|value| !value.is_empty())?));
        let mut environment: BTreeMap<_, _> =
            definition.manifest.environment.iter().filter_map(read).collect();

        if definition.migrator.is_some() {
            let url = self.require_database(definition.name())?.url()?;
            environment.insert(DATABASE_URL.to_owned(), url);
        }

        Ok(environment)
    }

    pub fn access(&self) -> Option<&Arc<Access>> {
        self.host.as_ref().map(|host| &host.access)
    }
}

async fn read_definitions(folder: &Path, all_are_plugins: bool) -> Result<Vec<&'static Definition>> {
    if !fs::try_exists(folder).await? {
        return Ok(Vec::new());
    }

    let mut entries = fs::read_dir(folder).await?;
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut found = Vec::new();

    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();

        if fs::metadata(&path).await?.is_dir() {
            folders.push(path);
        }
    }

    folders.sort();

    for folder in folders {
        match Definition::read(&folder).await? {
            Some(definition) => found.push(definition),
            None if all_are_plugins && !is_hidden(&folder) => {
                return Err(ManifestError::missing(&folder).into());
            }
            None => {}
        }
    }

    Ok(found)
}
