use tanuki::events::ModelsChanged;
use tanuki::models::Model;
use tanuki::plugin::{ModelCatalog, ModelOffer};
use tanuki::prelude::*;
use tanuki::schema::model::{ModelCreate, ModelDetail, ModelId, ModelProviderListItem};
use tanuki::services::Models;

use crate::queries::model::{self as queries, ModelDefinition};
use crate::services::quoted;

const ADDED_AT_ONCE: usize = 20;
const NAME_LENGTH: usize = 100;
const SLUG_LENGTH: usize = 60;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ModelError {
    #[error("there's no model with the ID '{id}'")]
    #[failure(status = NOT_FOUND, name = "ModelNotFoundError")]
    NotFound { id: String },
    #[error("a model named '{name}' already exists")]
    #[failure(status = CONFLICT, name = "ModelExistsError")]
    Exists { name: String },
    #[error("'{runtime}' doesn't offer the model '{model}'")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "ModelNotOfferedError")]
    NotOffered { runtime: String, model: String },
    #[error("the default thinking level has to be one of the levels bots can choose")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "ModelThinkingError")]
    Thinking,
    #[error("'{name}' is used by {}; give them another model first", quoted(bots))]
    #[failure(status = CONFLICT, name = "ModelInUseError")]
    InUse { name: String, bots: Vec<String> },
    #[error("'{name}' is the default; make another model the default first")]
    #[failure(status = CONFLICT, name = "ModelIsDefaultError")]
    Default { name: String },
}

#[derive(Service)]
#[service(dyn Models)]
pub struct ModelService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

#[async_trait]
impl Models for ModelService {
    async fn catalog(&self) -> Result<ModelCatalog> {
        let offers = queries::list_offers(&self.db).await?;
        let models = queries::list_models(&self.db).await?;
        Ok(ModelCatalog::new(self.context.registry.plugins(), &offers, &models))
    }

    async fn offer(&self, offer: ModelOffer) -> Result {
        let new = !queries::exists_offer(&self.db, &offer.runtime).await?;

        if !queries::update_offer(&self.db, &offer).await? {
            return Ok(());
        }

        if new && offer.models.len() <= ADDED_AT_ONCE {
            queries::lock_models(&self.db).await?;

            for choice in offer.models {
                self.add_offered(&offer.runtime, choice).await?;
            }
        }

        self.announce(offer.runtime).await
    }
}

impl ModelService {
    pub async fn list(&self) -> Result<Vec<ModelDetail>> {
        let catalog = self.catalog().await?;
        let bots = queries::list_model_bots(&self.db).await?;
        let used_by = |id: &str| {
            bots.iter().filter(|(model_id, _)| model_id == id).map(|(_, bot)| bot.clone()).collect()
        };

        let models = queries::list_models(&self.db).await?.into_iter();
        Ok(models
            .map(|model| ModelDetail {
                bots: used_by(&model.id),
                offered: catalog.find(&model.id).is_some_and(|entry| entry.offered),
                id: model.id,
                name: model.name,
                description: model.description,
                runtime: model.runtime,
                provider_model: model.provider_model,
                thinking: model.thinking.map(|levels| levels.0),
                default_thinking: model.default_thinking.map(|level| level.0),
                default: model.is_default,
            })
            .collect())
    }

    pub async fn list_providers(&self) -> Result<Vec<ModelProviderListItem>> {
        Ok(self.catalog().await?.providers().to_vec())
    }

    pub async fn create(&self, draft: ModelCreate) -> Result {
        queries::lock_models(&self.db).await?;
        let definition = self.define(draft, None).await?;
        self.add(definition).await
    }

    pub async fn update(&self, id: &ModelId, draft: ModelCreate) -> Result {
        let held = self.lock(id).await?;
        let definition = self.define(draft, Some(&held)).await?;
        queries::update_model(&self.db, id, &definition).await?;
        self.announce(definition.runtime).await
    }

    pub async fn choose_default(&self, id: &ModelId) -> Result {
        let chosen = self.lock(id).await?;
        queries::update_default_model(&self.db, id).await?;
        self.announce(chosen.runtime).await
    }

    pub async fn delete(&self, id: &ModelId) -> Result {
        let model = self.lock(id).await?;

        if model.is_default {
            return Err(ModelError::Default { name: model.name }.into());
        }

        let bots = queries::list_model_bots(&self.db).await?.into_iter();
        let bots: Vec<_> = bots.filter(|(used, _)| *used == model.id).map(|(_, bot)| bot).collect();

        if !bots.is_empty() {
            return Err(ModelError::InUse { name: model.name, bots }.into());
        }

        queries::delete_model(&self.db, id).await?;
        self.announce(model.runtime).await
    }

    async fn lock(&self, id: &str) -> Result<Model> {
        queries::lock_models(&self.db).await?;
        let found = queries::find_model(&self.db, id).await?;
        Ok(found.ok_or_else(|| ModelError::NotFound { id: id.to_owned() })?)
    }

    async fn define(&self, draft: ModelCreate, held: Option<&Model>) -> Result<ModelDefinition> {
        let definition = ModelDefinition {
            name: draft.name.into_inner(),
            description: draft.description.map(String::from).unwrap_or_default(),
            runtime: draft.runtime.into_inner(),
            provider_model: draft.provider_model.into_inner(),
            thinking: draft.thinking,
            default_thinking: draft.default_thinking,
        };
        let besides = held.map(|held| held.id.as_str());

        if queries::exists_model_name(&self.db, &definition.name, besides).await? {
            return Err(ModelError::Exists { name: definition.name }.into());
        }

        if let (Some(levels), Some(default)) = (&definition.thinking, &definition.default_thinking)
            && !levels.contains(default)
        {
            return Err(ModelError::Thinking.into());
        }

        let ModelDefinition { runtime, provider_model: model, .. } = &definition;
        let unchanged = held.is_some_and(|held| held.runtime == *runtime && held.provider_model == *model);

        if !unchanged && !self.is_offered(runtime, model).await? {
            return Err(ModelError::NotOffered { runtime: runtime.clone(), model: model.clone() }.into());
        }

        Ok(definition)
    }

    async fn is_offered(&self, runtime: &str, model: &str) -> Result<bool> {
        let catalog = self.catalog().await?;
        let provider = catalog.providers().iter().find(|provider| provider.runtime == runtime);

        Ok(provider.is_some_and(|provider| {
            provider.unlisted || provider.models.iter().any(|choice| choice.model_id == model)
        }))
    }

    async fn add_offered(&self, runtime: &str, choice: ModelChoice) -> Result {
        if queries::exists_provider_model(&self.db, runtime, &choice.model_id).await? {
            return Ok(());
        }

        let definition = ModelDefinition {
            name: self.free_name(&choice, runtime).await?,
            description: choice.summary,
            runtime: runtime.to_owned(),
            provider_model: choice.model_id,
            thinking: None,
            default_thinking: None,
        };
        self.save(&definition).await
    }

    async fn add(&self, definition: ModelDefinition) -> Result {
        self.save(&definition).await?;
        self.announce(definition.runtime).await
    }

    async fn save(&self, definition: &ModelDefinition) -> Result {
        let slug = slug(&definition.name);
        let mut id = slug.clone();
        let mut copy = 1;

        while queries::exists_model(&self.db, &id).await? {
            copy += 1;
            id = format!("{slug}-{copy}");
        }

        queries::create_model(&self.db, &id, definition).await
    }

    async fn free_name(&self, choice: &ModelChoice, runtime: &str) -> Result<String> {
        let short: String = choice.name.trim().chars().take(NAME_LENGTH).collect();
        let mut name = short.clone();
        let mut copy = 1;

        while queries::exists_model_name(&self.db, &name, None).await? {
            name = match copy {
                1 => format!("{short} ({runtime})"),
                _ => format!("{short} ({runtime} {copy})"),
            };
            copy += 1;
        }

        Ok(name)
    }

    async fn announce(&self, runtime: String) -> Result {
        self.events.emit(ModelsChanged { runtime }).await?;
        Ok(())
    }
}

fn slug(name: &str) -> String {
    let letters: String =
        name.chars().map(|letter| if letter.is_ascii_alphanumeric() { letter } else { ' ' }).collect();
    let words: Vec<_> = letters.split_whitespace().collect();
    let slug: String = words.join("-").to_ascii_lowercase().chars().take(SLUG_LENGTH).collect();

    if slug.is_empty() { "model".to_owned() } else { slug }
}
