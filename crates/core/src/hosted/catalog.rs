use std::collections::{BTreeMap, BTreeSet};
use std::env::var;
use std::path::{Path, PathBuf};

use tanuki::plugin::{linked, load, optional};
use tanuki::prelude::*;
use tanuki::settings::Settings;
use tokio::fs;

use crate::hosted::access::Access;
use crate::hosted::definition::Definition;
use crate::hosted::host::{Host, HostError, Program};
use crate::hosted::plugin::HostedPlugin;

const PLUGINS: &str = "plugins";

#[derive(Default)]
pub struct Catalog {
    hosted: BTreeMap<&'static str, &'static Definition>,
    host: Option<Host>,
}

impl Catalog {
    pub async fn read(settings: &Settings) -> Result<Self> {
        let own = settings.folder.as_ref().map(|folder| folder.join(PLUGINS));
        let mut hosted = BTreeMap::new();

        for folder in settings.bundled_plugins.iter().chain(&own) {
            for definition in read_definitions(folder).await? {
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
        Ok(Self { hosted, host })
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
        let program = Program::new(definition.name(), host, read_environment(definition))?;
        Ok(Arc::new(HostedPlugin::new(definition, Arc::new(program))))
    }

    pub fn access(&self) -> Option<&Arc<Access>> {
        self.host.as_ref().map(|host| &host.access)
    }
}

fn read_environment(definition: &Definition) -> BTreeMap<String, String> {
    let read = |name: &String| Some((name.clone(), var(name).ok().filter(|value| !value.is_empty())?));
    definition.manifest.environment.iter().filter_map(read).collect()
}

async fn read_definitions(folder: &Path) -> Result<Vec<&'static Definition>> {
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
        found.extend(Definition::read(&folder).await?);
    }

    Ok(found)
}
