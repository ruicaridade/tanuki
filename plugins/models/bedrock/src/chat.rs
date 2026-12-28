use rig_bedrock::client::BedrockRuntime;
use rig_bedrock::completion::Converse;
use rig_core::completion::{CacheRetention, Effort, OnUnsupported};
use rig_core::driver::Model;
use serde_json::{Map, Value};
use tanuki_provider::{Chat, ChatReply, ChatRequest, ModelError, async_trait};

use tanuki_rig as rig;

pub struct ConverseChat {
    pub model: Model<Converse, BedrockRuntime>,
    pub cache: CacheRetention,
    pub effort: Option<Effort>,
    pub fields: Map<String, Value>,
}

#[async_trait]
impl Chat for ConverseChat {
    async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError> {
        let mut request = rig::request(request)?.cache(self.cache).on_unsupported(OnUnsupported::Ignore);
        if let Some(effort) = self.effort {
            request = request.reasoning(effort);
        }
        if !self.fields.is_empty() {
            request = request.additional_params(Value::Object(self.fields.clone()));
        }

        rig::reply(&self.model.call(request).await.map_err(|error| rig::failure(&error))?)
    }
}
