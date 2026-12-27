use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use tanuki_provider::rig_core::catalog::{ModelSpec, ReasoningSupport};
use tanuki_provider::{Decimal, ModelChoice, Price, with_efforts};
use thiserror::Error;
use tracing::warn;

use crate::settings::OpenAiCompatibleSettings;

const TIMEOUT: Duration = Duration::from_secs(30);
const LARGEST: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum ListingError {
    #[error("the service rejected the API key, or needs one")]
    Key,
    #[error("the service redirects to another address, so set the base URL to the final one")]
    Redirected,
    #[error("the service answered its list of models with status {0}")]
    Status(StatusCode),
    #[error("the service's list of models is larger than {LARGEST} bytes")]
    TooLarge,
    #[error(
        "the service's list of models can't be read, so check that the base URL ends in /v1 or similar: {0}"
    )]
    Unreadable(#[from] serde_json::Error),
    #[error("the service can't be reached: {0}")]
    Unreachable(#[from] reqwest::Error),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Listing {
    Wrapped { data: Vec<Value> },
    Bare(Vec<Value>),
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ListedModel {
    pub id: String,
    #[serde(default, deserialize_with = "lenient")]
    name: Option<String>,
    #[serde(
        default,
        deserialize_with = "lenient",
        alias = "max_model_len",
        alias = "context_window",
        alias = "max_context_length"
    )]
    context_length: Option<u32>,
    #[serde(default, deserialize_with = "lenient")]
    architecture: Option<Architecture>,
    #[serde(default, deserialize_with = "lenient")]
    pricing: Option<Pricing>,
    #[serde(default, deserialize_with = "lenient")]
    supported_parameters: Option<Vec<String>>,
    #[serde(default, deserialize_with = "lenient")]
    endpoints: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Architecture {
    input_modalities: Option<Vec<String>>,
    output_modalities: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct Pricing {
    prompt: String,
    completion: String,
    input_cache_read: Option<String>,
    input_cache_write: Option<String>,
}

impl ListedModel {
    pub fn describe(&mut self, spec: &ModelSpec) {
        self.name = Some(spec.display_name.clone());
        self.context_length = spec.context_window;

        let mut parameters = Vec::new();
        if spec.tools {
            parameters.push("tools".to_owned());
        }
        if spec.reasoning != ReasoningSupport::None {
            parameters.push("reasoning".to_owned());
        }
        self.supported_parameters = Some(parameters);
    }

    pub fn context_window(&self) -> Option<u32> {
        self.context_length.filter(|tokens| *tokens > 0)
    }

    pub fn price(&self) -> Option<Price> {
        let pricing = self.pricing.as_ref()?;
        let input = per_million(&pricing.prompt)?;
        let output = per_million(&pricing.completion)?;
        let cached = |price: &Option<String>| price.as_deref().and_then(per_million).unwrap_or(input);

        Some(Price {
            input,
            cache_read: cached(&pricing.input_cache_read),
            cache_write: cached(&pricing.input_cache_write),
            output,
        })
    }

    pub fn reads_images(&self) -> Option<bool> {
        let read = self.architecture.as_ref()?.input_modalities.as_ref()?;
        Some(read.iter().any(|kind| kind == "image"))
    }

    pub fn reasons(&self) -> bool {
        self.takes("reasoning").unwrap_or(false)
    }

    pub fn suits_bots(&self) -> bool {
        let written =
            self.architecture.as_ref().and_then(|architecture| architecture.output_modalities.as_ref());
        let writes = written.is_none_or(|written| written.iter().any(|kind| kind == "text"));
        let answers = self.endpoints.as_ref().is_none_or(|endpoints| {
            endpoints.iter().any(|path| path.ends_with("/chat/completions") || path.ends_with("/responses"))
        });

        writes && answers && self.takes("tools").unwrap_or(true)
    }

    pub fn choice(&self, reasoning: &ReasoningSupport) -> ModelChoice {
        let size = self.context_window().map(|tokens| format!("Reads {}. ", size(tokens)));
        let price = match self.price() {
            Some(price) if price.input.is_zero() && price.output.is_zero() => "Free.".to_owned(),
            Some(Price { input, output, .. }) => {
                format!("${} in and ${} out per million tokens.", input.normalize(), output.normalize())
            }
            None => "Price unknown.".to_owned(),
        };

        let mut choice = ModelChoice::from(self.id.as_str());
        choice.name = self.name.clone().unwrap_or(choice.name);
        choice.summary = size.unwrap_or_default() + &price;
        with_efforts(choice, reasoning)
    }

    fn takes(&self, parameter: &str) -> Option<bool> {
        let taken = self.supported_parameters.as_ref()?;
        Some(taken.iter().any(|name| name == parameter))
    }
}

pub async fn list(
    client: &Client,
    settings: &OpenAiCompatibleSettings,
) -> Result<Vec<ListedModel>, ListingError> {
    let mut request = client.get(format!("{}/models", settings.address())).timeout(TIMEOUT);
    if let Some(key) = settings.key() {
        request = request.bearer_auth(key);
    }

    let mut response = request.send().await?;
    match response.status() {
        status if status.is_success() => {}
        status if status.is_redirection() => return Err(ListingError::Redirected),
        StatusCode::UNAUTHORIZED => return Err(ListingError::Key),
        StatusCode::FORBIDDEN
        | StatusCode::NOT_FOUND
        | StatusCode::METHOD_NOT_ALLOWED
        | StatusCode::NOT_IMPLEMENTED => {
            warn!(status = %response.status(), "the service doesn't list its models");
            return Ok(Vec::new());
        }
        status => return Err(ListingError::Status(status)),
    }

    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > LARGEST {
            return Err(ListingError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }

    let entries = match serde_json::from_slice(&body)? {
        Listing::Wrapped { data } | Listing::Bare(data) => data,
    };
    Ok(entries.into_iter().filter_map(|entry| serde_json::from_value(entry).ok()).collect())
}

fn lenient<'de, Source, Known>(source: Source) -> Result<Option<Known>, Source::Error>
where
    Source: Deserializer<'de>,
    Known: for<'known> Deserialize<'known>,
{
    Ok(serde_json::from_value(Value::deserialize(source)?).ok())
}

fn per_million(price_per_token: &str) -> Option<Decimal> {
    let price = Decimal::from_str_exact(price_per_token)
        .or_else(|_| Decimal::from_scientific(price_per_token))
        .ok()?;

    if price.is_sign_negative() {
        return None;
    }
    price.checked_mul(Decimal::from(1_000_000))
}

fn size(tokens: u32) -> String {
    match tokens {
        0..1_000 => format!("{tokens} tokens"),
        1_000..1_000_000 => format!("{}k tokens", tokens / 1_000),
        _ => format!("{}M tokens", Decimal::new((tokens / 100_000).into(), 1).normalize()),
    }
}
