use std::path::{Path, PathBuf};

use serde_json::Value;
use tanuki::prelude::*;
use tanuki::protocol::PLUGIN_MANIFEST;
use tanuki::schema::connection::PluginName;
use tanuki::schema::{JsonObject, parse};
use tanuki::skills::SkillDirectory;
use tokio::fs;

use crate::hosted::events::{self, HostedKind};
use crate::hosted::fields::Fields;

const SKILLS: &str = "skills";

#[derive(Debug, thiserror::Error, Failure)]
#[error("{} can't be used: {reason}", path.display())]
#[failure(name = "PluginManifestError")]
pub struct ManifestError {
    path: PathBuf,
    reason: String,
}

#[schema]
pub struct Manifest {
    pub name: PluginName,
    #[garde(length(min = 1, max = 1000))]
    pub description: String,
    #[garde(length(min = 1), inner(length(min = 1)))]
    pub run: Vec<String>,
    #[serde(default)]
    pub connection: Option<ConnectionManifest>,
    #[serde(default)]
    #[garde(dive)]
    pub tools: Vec<ToolPermission>,
    #[serde(default)]
    #[garde(dive)]
    pub events: Vec<EventManifest>,
    #[serde(default)]
    pub action: Option<ActionManifest>,
}

#[schema]
pub struct ConnectionManifest {
    #[serde(default = "no_fields")]
    pub credential: Value,
    #[serde(default = "no_fields")]
    pub settings: Value,
    #[serde(default = "no_fields")]
    pub bot_settings: Value,
    #[serde(default)]
    pub checkable: bool,
    #[serde(default)]
    pub credential_bound_fields: Vec<String>,
}

#[schema]
pub struct EventManifest {
    #[serde(rename = "type")]
    #[garde(length(min = 1, max = 200))]
    pub event_type: String,
    pub schema: Value,
    #[serde(default)]
    pub trigger_fields: Vec<String>,
    #[serde(default = "yes")]
    pub starts_workflows: bool,
}

#[schema]
pub struct ActionManifest {
    pub label: String,
    pub target_hint: String,
    pub tool: String,
    #[serde(default)]
    pub receipt: Option<String>,
}

pub struct ConnectionFields {
    pub credential: Fields,
    pub settings: Fields,
    pub bot_settings: Fields,
    pub bound: Vec<&'static str>,
}

pub struct Definition {
    pub manifest: Manifest,
    pub connection: Option<ConnectionFields>,
    pub kinds: Vec<HostedKind>,
    pub skills: Option<SkillDirectory>,
}

impl Definition {
    pub async fn read(folder: &Path) -> Result<Option<&'static Self>> {
        let path = folder.join(PLUGIN_MANIFEST);

        if !fs::try_exists(&path).await? {
            return Ok(None);
        }

        let unusable = |reason: String| ManifestError { path: path.clone(), reason };
        let content = fs::read(&path).await.map_err(|error| unusable(error.to_string()))?;
        let content: Value = serde_json::from_slice(&content).map_err(|error| unusable(error.to_string()))?;
        let mut manifest: Manifest = parse(content).map_err(|error| unusable(error.to_string()))?;

        for tool in &mut manifest.tools {
            tool.external_write &= !tool.read_only;
        }

        let skills = folder.join(SKILLS);
        let skills = fs::try_exists(&skills).await?.then(|| SkillDirectory::folder(skills));
        let definition = Self::new(manifest, skills).map_err(unusable)?;
        Ok(Some(Box::leak(Box::new(definition))))
    }

    fn new(manifest: Manifest, skills: Option<SkillDirectory>) -> Result<Self, String> {
        check_tools(&manifest)?;
        check_action(&manifest)?;

        let receipt = manifest.action.as_ref().and_then(|action| action.receipt.as_deref());
        let kinds = manifest
            .events
            .iter()
            .map(|event| events::declare(&manifest.name, event, receipt == Some(&*event.event_type)))
            .collect::<Result<_, _>>()?;
        let connection = match &manifest.connection {
            Some(connection) => Some(ConnectionFields {
                credential: Fields::new(&connection.credential)?,
                settings: Fields::new(&connection.settings)?,
                bot_settings: Fields::new(&connection.bot_settings)?,
                bound: connection
                    .credential_bound_fields
                    .iter()
                    .map(|field| &*Box::leak(field.clone().into_boxed_str()))
                    .collect(),
            }),
            None => None,
        };
        let connected = connection.is_some();
        let skills = skills.map(|skills| if connected { skills.connected() } else { skills });

        Ok(Self { manifest, connection, kinds, skills })
    }

    pub fn name(&self) -> &str {
        &self.manifest.name
    }

    pub fn kind(&self, event_type: &str) -> Option<&HostedKind> {
        self.kinds.iter().find(|found| found.kind.name == event_type)
    }

    pub fn tool(&self, name: &str) -> Option<&ToolPermission> {
        self.manifest.tools.iter().find(|tool| *tool.name == *name)
    }
}

fn check_tools(manifest: &Manifest) -> Result<(), String> {
    for tool in &manifest.tools {
        if let Some(server) = &tool.server
            && !tool.name.starts_with(&format!("{server}_"))
        {
            return Err(format!(
                "{:?} comes from {server:?}, so its name starts with {server}_",
                tool.name.as_str()
            ));
        }
    }

    Ok(())
}

fn check_action(manifest: &Manifest) -> Result<(), String> {
    let Some(action) = &manifest.action else {
        return Ok(());
    };

    if manifest.connection.is_none() {
        return Err("an action needs a connection".to_owned());
    }

    if !manifest.tools.iter().any(|tool| *tool.name == *action.tool && tool.server.is_none()) {
        return Err(format!("the action uses {:?}, which isn't one of the plugin's own tools", action.tool));
    }

    if let Some(receipt) = &action.receipt
        && !manifest.events.iter().any(|event| event.event_type == *receipt)
    {
        return Err(format!("the action's receipt {receipt:?} isn't one of the plugin's events"));
    }

    Ok(())
}

fn no_fields() -> Value {
    JsonObject::from_iter([
        ("type".to_owned(), "object".into()),
        ("properties".to_owned(), JsonObject::new().into()),
        ("additionalProperties".to_owned(), false.into()),
    ])
    .into()
}

fn yes() -> bool {
    true
}
