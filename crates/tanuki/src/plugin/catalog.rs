use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::error::{Failure, Result};
use crate::plugin::{Plugin, Runtime};
use crate::protocol::{ModelAlternative, ModelChoice};

#[derive(Debug, thiserror::Error, Failure)]
#[error("'{model_id}' isn't one of the models bots can use; list the models first")]
#[failure(status = UNPROCESSABLE_ENTITY, name = "BotModelError")]
pub struct BotModelError {
    pub model_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelOffer {
    pub runtime: String,
    pub pool: String,
    pub models: Vec<ModelChoice>,
}

#[derive(Clone)]
pub struct CatalogEntry {
    pub model_id: String,
    pub plugin: Arc<dyn Plugin>,
    pub choice: ModelChoice,
}

impl CatalogEntry {
    pub fn runtime(&self) -> &dyn Runtime {
        self.plugin.runtime().unwrap_or_else(|| unreachable!("a catalog entry comes from a runtime"))
    }
}

pub struct ModelCatalog {
    entries: Vec<CatalogEntry>,
    pub default_model_id: String,
}

impl ModelCatalog {
    pub fn new(plugins: &[Arc<dyn Plugin>], offers: &[ModelOffer], default_model_id: Option<&str>) -> Self {
        let offered: Vec<_> = plugins
            .iter()
            .filter_map(|plugin| Some((plugin, choices(plugin.name(), plugin.runtime()?, offers))))
            .flat_map(|(plugin, choices)| choices.into_iter().map(move |choice| (plugin, choice)))
            .collect();
        let mut labels: HashMap<&str, Vec<String>> = HashMap::new();

        for (plugin, choice) in &offered {
            labels.entry(&choice.name).or_default().push(format!("{} / {}", plugin.name(), choice.name));
        }

        let mut names = HashSet::new();
        let entry = |(plugin, choice): &(&Arc<dyn Plugin>, ModelChoice)| {
            let runtime = plugin.name();
            let named = format!("{runtime} / {}", choice.name);
            let name = match names.insert(named.clone()) {
                true => named,
                false => format!("{named} ({})", choice.model_id),
            };
            let alternatives =
                choice.alternatives.iter().filter_map(|other| qualify(other, runtime, &labels)).collect();

            CatalogEntry {
                model_id: format!("{runtime}:{}", choice.model_id),
                plugin: Arc::clone(plugin),
                choice: ModelChoice { name, alternatives, ..choice.clone() },
            }
        };
        let entries: Vec<_> = offered.iter().map(entry).collect();

        let first = entries.first().map_or("unassigned", |entry| &entry.model_id);
        let default_model_id = default_model_id.unwrap_or(first).to_owned();

        Self { entries, default_model_id }
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    pub fn listed(&self) -> impl Iterator<Item = &CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| !entry.choice.deprecated || entry.model_id == self.default_model_id)
    }

    pub fn find(&self, model_id: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.model_id == model_id)
    }

    pub fn get(&self, model_id: &str) -> Result<&CatalogEntry> {
        self.find(model_id).ok_or_else(|| BotModelError { model_id: model_id.to_owned() }.into())
    }

    pub fn name<'a>(&'a self, model_id: &'a str) -> &'a str {
        self.find(model_id).map_or(model_id, |entry| &entry.choice.name)
    }

    pub fn named(&self, name: &str) -> Result<&str> {
        let found = self.entries.iter().find(|entry| entry.choice.name == name);
        Ok(&found.ok_or_else(|| BotModelError { model_id: name.to_owned() })?.model_id)
    }
}

fn choices(name: &str, runtime: &dyn Runtime, offers: &[ModelOffer]) -> Vec<ModelChoice> {
    let offered = offers.iter().filter(|offer| offer.runtime == name).flat_map(|offer| {
        offer.models.iter().filter(|model| runtime.allows_offer(&offer.pool, &model.model_id))
    });
    let mut choices = runtime.models();
    let fixed = choices.len();

    for model in offered {
        match choices.iter().position(|known| known.model_id == model.model_id) {
            Some(place) if place < fixed => choices[place] = model.clone(),
            Some(_) => {}
            None => choices.push(model.clone()),
        }
    }

    choices
}

fn qualify(
    alternative: &ModelAlternative,
    runtime: &str,
    labels: &HashMap<&str, Vec<String>>,
) -> Option<ModelAlternative> {
    let candidates = labels.get(alternative.name.as_str())?;
    let own = format!("{runtime} / {}", alternative.name);

    let name = match candidates.as_slice() {
        _ if candidates.contains(&own) => own,
        [only] => only.clone(),
        _ => return None,
    };

    Some(ModelAlternative { name, difference: alternative.difference.clone() })
}
