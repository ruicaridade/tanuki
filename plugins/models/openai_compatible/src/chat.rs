use tanuki_provider::rig_core::completion::{
    CompletionRequest, CompletionResponse, Effort, GenerationOptions,
};
use tanuki_provider::rig_core::driver::Model;
use tanuki_provider::rig_core::error::ProviderError;
use tanuki_provider::rig_core::http_client::DynHttpClient;
use tanuki_provider::rig_core::providers::openai::wire::OpenAiWire;
use tanuki_provider::{Chat, ModelError, async_trait};
use tracing::warn;

use crate::provider::NAME;

const SPENT: &[&str] = &["insufficient_quota", "billing_hard_limit_reached", "insufficient_credits"];
const IMAGES: &[&str] = &["image", "multimodal"];

pub struct StreamedChat {
    pub name: String,
    pub model: Model<OpenAiWire, DynHttpClient>,
    pub takes_options: bool,
    pub effort: Option<Effort>,
}

#[async_trait]
impl Chat for StreamedChat {
    fn name(&self) -> &str {
        NAME
    }

    async fn ask(&self, mut request: CompletionRequest) -> Result<CompletionResponse, ModelError> {
        if !self.takes_options {
            request = request.options(GenerationOptions::new());
        } else if let Some(effort) = self.effort {
            request = request.reasoning(effort);
        }

        let answer = match self.model.stream(request) {
            Ok(stream) => stream.finish().await,
            Err(error) => Err(error),
        };
        answer.map_err(|error| self.explain(error))
    }
}

impl StreamedChat {
    fn explain(&self, error: ProviderError) -> ModelError {
        let report = error.report();
        if report.is_context_overflow() {
            return Box::new(error).into();
        }

        let code = report.code.as_deref().unwrap_or_default();
        let status = report.http_status.unwrap_or_default();
        let said = report.provider_response_body().unwrap_or(&report.message).to_lowercase();
        let model = &self.name;

        let reason = match status {
            401 => "The model provider rejected this worker's API key, or needs one. \
                    Ask whoever runs Tanuki to check it"
                .to_owned(),
            300..400 => "The model provider moved to another address. Ask whoever runs Tanuki to correct it"
                .to_owned(),
            402 => out_of_credit(),
            _ if SPENT.contains(&code) => out_of_credit(),
            400..500 if !report.retryable && IMAGES.iter().any(|word| said.contains(word)) => {
                format!(
                    "The model {model} refused an image in this conversation. \
                     Choose a model that reads images, or start a new conversation"
                )
            }
            403 => format!(
                "The model provider refused this request to {model}. \
                 Its API key may not cover the model, or its rules may not allow the message"
            ),
            404 => return self.unknown(status, code),
            _ if code == "model_not_found" || said.contains("is not a valid model") => {
                return self.unknown(status, code);
            }
            _ => return Box::new(error).into(),
        };

        warn!(status, code, model, "the model provider refused a request");
        ModelError::Refused(reason)
    }

    fn unknown(&self, status: u16, code: &str) -> ModelError {
        warn!(status, code, model = self.name, "the model provider doesn't have the model");
        ModelError::Unknown(self.name.clone())
    }
}

fn out_of_credit() -> String {
    "The account at the model provider is out of credit. Ask whoever runs Tanuki to add some".to_owned()
}
