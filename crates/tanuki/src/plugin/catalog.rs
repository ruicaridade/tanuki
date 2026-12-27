use std::sync::Arc;

use crate::error::{Failure, Result};
use crate::models::{Bot, Model};
use crate::plugin::{Plugin, Runtime};
use crate::protocol::{ModelChoice, ThinkingLevel};
use crate::schema::model::ModelProviderListItem;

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
    pub unlisted: bool,
}

#[derive(Clone)]
pub struct CatalogEntry {
    pub model_id: String,
    pub plugin: Arc<dyn Plugin>,
    pub choice: ModelChoice,
    pub offered: bool,
}

impl CatalogEntry {
    pub fn runtime(&self) -> &dyn Runtime {
        self.plugin.runtime().unwrap_or_else(|| unreachable!("a catalog entry comes from a runtime"))
    }

    pub fn thinking<'a>(&'a self, wanted: Option<&'a ThinkingLevel>) -> Option<&'a ThinkingLevel> {
        wanted.filter(|level| self.choice.thinking.contains(level)).or(self.choice.default_thinking.as_ref())
    }
}

pub struct ModelCatalog {
    entries: Vec<CatalogEntry>,
    providers: Vec<ModelProviderListItem>,
    default_model_id: Option<String>,
}

impl ModelCatalog {
    pub fn new(plugins: &[Arc<dyn Plugin>], offers: &[ModelOffer], models: &[Model]) -> Self {
        let find = |model: &Model| plugins.iter().find(|plugin| plugin.name() == model.runtime);
        let entries = models.iter().filter_map(|model| entry(model, find(model)?, offers));
        let providers = plugins.iter().filter_map(|plugin| provider(&**plugin, offers));

        Self {
            entries: entries.collect(),
            providers: providers.collect(),
            default_model_id: models.iter().find(|model| model.is_default).map(|model| model.id.clone()),
        }
    }

    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    pub fn providers(&self) -> &[ModelProviderListItem] {
        &self.providers
    }

    pub fn default_model_id(&self) -> Option<&str> {
        self.default_model_id.as_deref()
    }

    pub fn find(&self, model_id: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.model_id == model_id)
    }

    pub fn find_for(&self, bot: &Bot) -> Option<&CatalogEntry> {
        self.find(bot.model_id.as_deref().or(self.default_model_id())?)
    }

    pub fn get(&self, model_id: &str) -> Result<&CatalogEntry> {
        self.find(model_id).ok_or_else(|| BotModelError { model_id: model_id.to_owned() }.into())
    }

    pub fn named(&self, name: &str) -> Result<&str> {
        let found = self.entries.iter().find(|entry| entry.choice.name == name);
        Ok(&found.ok_or_else(|| BotModelError { model_id: name.to_owned() })?.model_id)
    }
}

fn entry(model: &Model, plugin: &Arc<dyn Plugin>, offers: &[ModelOffer]) -> Option<CatalogEntry> {
    let runtime = plugin.runtime()?;
    let id = &model.provider_model;
    let provided = choices(runtime, offers).into_iter().find(|choice| choice.model_id == *id);
    let kept = model.thinking.as_ref().map(|levels| &levels.0);
    let thinking: Vec<_> = match (&provided, kept) {
        (None, kept) => kept.cloned().unwrap_or_default(),
        (Some(choice), None) => choice.thinking.clone(),
        (Some(choice), Some(kept)) => {
            choice.thinking.iter().filter(|level| kept.contains(level)).cloned().collect()
        }
    };
    let usual = provided.as_ref().and_then(|choice| choice.default_thinking.as_ref());
    let default = model.default_thinking.as_ref().map(|level| &level.0);
    let default_thinking =
        [default, usual].into_iter().flatten().find(|level| thinking.contains(level)).cloned();

    let mut heard = offers.iter().filter(|offer| offer.runtime == model.runtime).peekable();
    let offered = provided.is_some()
        || heard.peek().is_none()
        || heard.any(|offer| offer.unlisted && runtime.allows_offer(&offer.pool, id));

    Some(CatalogEntry {
        model_id: model.id.clone(),
        plugin: Arc::clone(plugin),
        choice: ModelChoice {
            model_id: id.clone(),
            name: model.name.clone(),
            summary: model.description.clone(),
            thinking,
            default_thinking,
        },
        offered,
    })
}

fn provider(plugin: &dyn Plugin, offers: &[ModelOffer]) -> Option<ModelProviderListItem> {
    let runtime = plugin.runtime()?;
    let mut own = offers.iter().filter(|offer| offer.runtime == plugin.name());

    Some(ModelProviderListItem {
        runtime: plugin.name().to_owned(),
        unlisted: own.any(|offer| offer.unlisted && runtime.allows_offer(&offer.pool, "")),
        models: choices(runtime, offers),
    })
}

fn choices(runtime: &dyn Runtime, offers: &[ModelOffer]) -> Vec<ModelChoice> {
    let offered = offers.iter().filter(|offer| offer.runtime == runtime.name()).flat_map(|offer| {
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
