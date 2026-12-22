use std::collections::HashMap;
use std::sync::Arc;

use crate::error::{Failure, Result};
use crate::plugin::{Plugin, PluginError, Runtime};
use crate::schema::bot::BotModelAlternative;

#[derive(Clone, Debug, PartialEq)]
pub struct ModelChoice {
    pub model_id: String,
    pub name: String,
    pub summary: String,
    pub best_for: String,
    pub alternatives: Vec<BotModelAlternative>,
    pub deprecated: bool,
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("{model_id:?} isn't one of the models bots can use; list the models first")]
#[failure(status = UNPROCESSABLE_ENTITY, name = "BotModelError")]
pub struct BotModelError {
    pub model_id: String,
}

#[derive(Clone)]
pub struct CatalogEntry {
    pub model_id: String,
    pub plugin: Arc<dyn Plugin>,
    pub choice: ModelChoice,
}

impl CatalogEntry {
    pub fn runtime(&self) -> &dyn Runtime {
        self.plugin
            .runtime()
            .unwrap_or_else(|| unreachable!("a catalog entry comes from a runtime"))
    }
}

pub struct ModelCatalog {
    entries: Vec<CatalogEntry>,
    pub default_model_id: String,
}

impl ModelCatalog {
    pub fn new(plugins: &[Arc<dyn Plugin>], default_model_id: Option<&str>) -> Result<Self> {
        let offered: Vec<_> = plugins
            .iter()
            .filter_map(|plugin| Some((plugin, plugin.runtime()?.models())))
            .flat_map(|(plugin, choices)| choices.into_iter().map(move |choice| (plugin, choice)))
            .collect();
        let mut labels: HashMap<&str, Vec<String>> = HashMap::new();

        for (plugin, choice) in &offered {
            labels
                .entry(&choice.name)
                .or_default()
                .push(format!("{} / {}", plugin.name(), choice.name));
        }

        let mut entries: Vec<CatalogEntry> = Vec::new();

        for (plugin, choice) in &offered {
            let runtime = plugin.name();
            let model_id = format!("{runtime}:{}", choice.model_id);
            let name = format!("{runtime} / {}", choice.name);

            if entries.iter().any(|entry| entry.model_id == model_id) {
                return Err(
                    PluginError::registration(format!("model {model_id:?} is provided twice")).into(),
                );
            }

            if entries.iter().any(|entry| entry.choice.name == name) {
                return Err(PluginError::registration(format!("two models are named {name:?}")).into());
            }

            let alternatives = choice
                .alternatives
                .iter()
                .map(|alternative| qualify(alternative, runtime, &labels))
                .collect::<Result<_>>()?;
            let choice = ModelChoice {
                name,
                alternatives,
                ..choice.clone()
            };
            entries.push(CatalogEntry {
                model_id,
                plugin: Arc::clone(plugin),
                choice,
            });
        }

        let first = entries.first().map_or("unassigned", |entry| &entry.model_id);
        let default = default_model_id.unwrap_or(first).to_owned();
        let known = entries.iter().any(|entry| entry.model_id == default);

        if !known && (!entries.is_empty() || default_model_id.is_some()) {
            let reason = format!("the default model {default:?} isn't provided by any runtime");
            return Err(PluginError::registration(reason).into());
        }

        Ok(Self {
            entries,
            default_model_id: default,
        })
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    pub fn find(&self, model_id: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.model_id == model_id)
    }

    pub fn get(&self, model_id: &str) -> Result<&CatalogEntry> {
        self.find(model_id).ok_or_else(|| {
            BotModelError {
                model_id: model_id.to_owned(),
            }
            .into()
        })
    }

    pub fn name<'a>(&'a self, model_id: &'a str) -> &'a str {
        self.find(model_id).map_or(model_id, |entry| &entry.choice.name)
    }

    pub fn named(&self, name: &str) -> Result<&str> {
        let found = self.entries.iter().find(|entry| entry.choice.name == name);
        Ok(&found
            .ok_or_else(|| BotModelError {
                model_id: name.to_owned(),
            })?
            .model_id)
    }
}

fn qualify(
    alternative: &BotModelAlternative,
    runtime: &str,
    labels: &HashMap<&str, Vec<String>>,
) -> Result<BotModelAlternative> {
    let candidates = labels
        .get(alternative.name.as_str())
        .map(Vec::as_slice)
        .unwrap_or_default();
    let own = format!("{runtime} / {}", alternative.name);

    let name = match candidates {
        _ if candidates.contains(&own) => own,
        [only] => only.clone(),
        _ => {
            let reason = format!(
                "runtime {runtime:?} suggests an unknown or ambiguous model {:?}",
                alternative.name
            );
            return Err(PluginError::registration(reason).into());
        }
    };

    Ok(BotModelAlternative {
        name,
        difference: alternative.difference.clone(),
    })
}
