use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;
use rig_reqwest::ReqwestClient;
use tanuki_provider::rig_core::catalog::{Catalog, ModelFacts, ModelSpec, ReasoningSupport};
use tanuki_provider::rig_core::providers::openai::wire::{Auth, Dialect, OPENAI, OPENROUTER, OpenAiWire};
use tanuki_provider::rig_core::providers::openai::{OpenAI, OpenAIConfig, Route};
use tanuki_provider::rig_core::providers::registry::ProviderId;
use tanuki_provider::{
    ChatModel, ModelChoice, ModelError, ModelRequest, OFFERED_MODELS, Provider, SetupError, async_trait,
    effort,
};
use thiserror::Error;
use tracing::warn;

use crate::chat::StreamedChat;
use crate::listing::{ListedModel, ListingError, list};
use crate::settings::{Api, OpenAiCompatibleSettings, SettingsError};

pub const NAME: &str = "openai_compatible";
const ANY_SERVICE: Dialect = Dialect::gateway(NAME, "", "");
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Error)]
pub enum ConnectError {
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error(transparent)]
    Listing(#[from] ListingError),
    #[error("the HTTP client couldn't be built: {0}")]
    Client(#[from] reqwest::Error),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    OpenAi,
    OpenRouter,
    Other,
}

impl Service {
    fn at(settings: &OpenAiCompatibleSettings) -> Self {
        if settings.is_at("api.openai.com") {
            Self::OpenAi
        } else if settings.is_at("openrouter.ai") {
            Self::OpenRouter
        } else {
            Self::Other
        }
    }

    fn known(self, model: &str) -> Option<Arc<ModelSpec>> {
        let vendor = ProviderId::catalog(self.dialect().name)?;
        Some(Catalog::builtin().get(vendor, model)?.shared())
    }

    fn reasoning(self, model: &ListedModel) -> ReasoningSupport {
        match self {
            Self::Other => ReasoningSupport::None,
            Self::OpenAi | Self::OpenRouter if !model.reasons() => ReasoningSupport::None,
            Self::OpenAi | Self::OpenRouter => match self.known(&model.id) {
                Some(spec) => spec.reasoning.clone(),
                None => ReasoningSupport::Unknown { default: None },
            },
        }
    }

    const fn dialect(self) -> &'static Dialect {
        match self {
            Self::OpenAi => &OPENAI,
            Self::OpenRouter => &OPENROUTER,
            Self::Other => &ANY_SERVICE,
        }
    }
}

pub struct OpenAiCompatible {
    client: OpenAI,
    service: Service,
    settings: OpenAiCompatibleSettings,
    offered: Vec<ModelChoice>,
    listed: HashMap<String, ListedModel>,
}

impl OpenAiCompatible {
    pub async fn from_environment() -> Result<Self, ConnectError> {
        Self::connect(OpenAiCompatibleSettings::from_environment()?).await
    }

    pub async fn connect(settings: OpenAiCompatibleSettings) -> Result<Self, ConnectError> {
        let settings = settings.checked()?;
        let service = Service::at(&settings);

        let mut builder = Client::builder().redirect(Policy::none()).connect_timeout(CONNECT_TIMEOUT);
        if !settings.is_encrypted() {
            builder = builder.no_proxy();
        }
        let http = builder.build()?;

        let mut listed = list(&http, &settings).await?;
        if service == Service::OpenAi {
            listed.retain_mut(is_in_catalogue);
        }

        let route = match settings.api {
            Api::Chat => Route::Chat,
            Api::Responses => Route::Responses,
        };
        let client = OpenAIConfig::with_key(service.dialect(), settings.key().unwrap_or_default())
            .with_base_url(settings.address())
            .with_auth(Auth::OptionalBearer)
            .with_route(route)
            .connect(ReqwestClient::from(http));

        Ok(Self {
            client,
            service,
            settings,
            offered: offered(service, &listed),
            listed: listed.into_iter().map(|model| (model.id.clone(), model)).collect(),
        })
    }

    fn wire(&self, model: &str, listed: Option<&ListedModel>) -> OpenAiWire {
        let wire = self.client.completion(model).wire;
        let Some(facts) = listed.and_then(facts) else {
            return wire;
        };

        match wire {
            OpenAiWire::Chat(chat) => OpenAiWire::Chat(chat.with_facts(facts)),
            OpenAiWire::Responses(responses) => OpenAiWire::Responses(responses.with_facts(facts)),
        }
    }
}

#[async_trait]
impl Provider for OpenAiCompatible {
    async fn models(&self) -> Result<Vec<ModelChoice>, SetupError> {
        Ok(self.offered.clone())
    }

    fn takes_unlisted(&self) -> bool {
        true
    }

    fn select(&self, wanted: ModelRequest<'_>) -> Result<ChatModel, ModelError> {
        let listed = self.listed.get(wanted.model);

        let mut model = self.client.completion(wanted.model);
        model.wire = self.wire(wanted.model, listed);
        let chat = StreamedChat {
            name: wanted.model.to_owned(),
            model: model.with_idle_timeout(Some(self.settings.read_timeout())),
            takes_options: self.service != Service::Other,
            effort: wanted.thinking.and_then(effort),
        };

        let mut chosen = ChatModel::from_chat(wanted.model, chat);
        if self.service == Service::OpenAi {
            chosen = chosen.with_price_catalogue("openai");
        }
        if let Some(price) = listed.and_then(ListedModel::price) {
            chosen = chosen.with_price(price);
        }

        let window = listed.and_then(ListedModel::context_window);
        match window.or(self.settings.context_window.map(Into::into)) {
            Some(tokens) => chosen = chosen.with_context_window(tokens),
            None => warn!(
                model = wanted.model,
                "the model's context size is unknown, so 200,000 tokens are assumed"
            ),
        }

        Ok(chosen)
    }
}

fn is_in_catalogue(model: &mut ListedModel) -> bool {
    let known = Service::OpenAi.known(&model.id);
    if let Some(spec) = &known {
        model.describe(spec);
    }
    known.is_some()
}

fn offered(service: Service, listed: &[ListedModel]) -> Vec<ModelChoice> {
    let mut offered: Vec<_> = listed
        .iter()
        .filter(|model| model.suits_bots())
        .map(|model| model.choice(&service.reasoning(model)))
        .filter(ModelChoice::is_valid)
        .collect();

    if offered.len() > OFFERED_MODELS {
        warn!(listed = offered.len(), offered = OFFERED_MODELS, "the service lists more models than fit");
        offered.truncate(OFFERED_MODELS);
    }
    offered.sort_by_cached_key(|model| model.name.to_lowercase());
    offered
}

fn facts(listed: &ListedModel) -> Option<ModelFacts> {
    let reads_images = listed.reads_images()?;
    let mut spec = ModelSpec::new(ProviderId::declare(NAME).ok()?, &listed.id);

    spec.input.text = true;
    spec.input.image = reads_images;
    spec.tools = true;
    if listed.reasons() {
        spec.reasoning = ReasoningSupport::Unknown { default: None };
    }
    Some(ModelFacts::new(spec))
}
