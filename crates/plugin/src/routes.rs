use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{any_service, post};
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData, Implementation,
    JsonObject, ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::{Value, json};
use tanuki_protocol::{
    CONTEXT_META, ChannelRequest, ComposeAnswer, ComposeRequest, ConnectionCheck, ConversationAnswer,
    DeliveryRequest, EVENTS_META, EventQuestion, FAILURE_META, HookAnswer, HookCall, LARGEST_PLUGIN_MESSAGE,
    OpenAnswer, PluginContext, PostRequest, RelatedAnswer, ReplyRequest, ResolveAnswer, ResolveRequest,
    SubscriptionAnswer, SubscriptionCheck, TokenAnswer, TokenRequest, WebRequest,
};

use crate::{Plugin, Refusal, ToolCall};

struct Tools<P>(Arc<P>);

pub fn router<P: Plugin>(plugin: P) -> Router {
    let plugin = Arc::new(plugin);
    let served = plugin.clone();
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_max_request_body_bytes(LARGEST_PLUGIN_MESSAGE);
    let tools: StreamableHttpService<_, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(Tools(served.clone())), Arc::default(), config);

    Router::new()
        .route("/turn", post(turn::<P>))
        .route("/resolve", post(resolve::<P>))
        .route("/check", post(check::<P>))
        .route("/token", post(token::<P>))
        .route("/resolve", post(resolve::<P>))
        .route("/deliver", post(deliver::<P>))
        .route("/hook", post(hook::<P>))
        .route("/receive", post(receive::<P>))
        .route("/request", post(request::<P>))
        .route("/compose", post(compose::<P>))
        .route("/initiator", post(initiator::<P>))
        .route("/related", post(related::<P>))
        .route("/conversation", post(conversation::<P>))
        .route("/subscription", post(subscription::<P>))
        .route("/reply", post(reply::<P>))
        .route("/channels/list", post(list_channels::<P>))
        .route("/channels/describe", post(describe_channel::<P>))
        .route("/channels/open", post(open_channel::<P>))
        .route("/channels/post", post(post_to_channel::<P>))
        .route("/mcp", any_service(tools))
        .layer(DefaultBodyLimit::max(LARGEST_PLUGIN_MESSAGE))
        .with_state(plugin)
}

async fn turn<P: Plugin>(State(plugin): State<Arc<P>>, Json(context): Json<PluginContext>) -> Response {
    answer(plugin.turn(context).await)
}

async fn resolve<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ResolveRequest>) -> Response {
    let ResolveRequest { context, tool, arguments } = asked;
    let call = ToolCall { name: tool, arguments, context };
    answer(plugin.resolve(call).await.map(|resolved| ResolveAnswer { resolved }))
}

async fn check<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ConnectionCheck>) -> Response {
    answer(plugin.check(asked).await.map(|()| JsonObject::new()))
}

async fn token<P: Plugin>(State(plugin): State<Arc<P>>, Json(request): Json<TokenRequest>) -> Response {
    answer(plugin.token(request).await.map(|token| TokenAnswer { token }))
}

async fn resolve<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ResolveRequest>) -> Response {
    let ResolveRequest { context, tool, arguments } = asked;
    let call = ToolCall { name: tool, arguments, context };
    answer(plugin.resolve(call).await.map(|resolved| ResolveAnswer { resolved }))
}

async fn deliver<P: Plugin>(State(plugin): State<Arc<P>>, Json(delivery): Json<DeliveryRequest>) -> Response {
    answer(plugin.deliver(delivery).await)
}

async fn hook<P: Plugin>(State(plugin): State<Arc<P>>, Json(call): Json<HookCall>) -> Response {
    answer(plugin.hook(call).await.map(|events| HookAnswer { events }))
}

async fn receive<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<WebRequest>) -> Response {
    answer(plugin.receive(asked).await)
}

async fn request<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<WebRequest>) -> Response {
    answer(plugin.request(asked).await)
}

async fn compose<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ComposeRequest>) -> Response {
    answer(plugin.compose(asked).await.map(|input| ComposeAnswer { input }))
}

async fn initiator<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<EventQuestion>) -> Response {
    answer(plugin.initiator(asked).await)
}

async fn related<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<EventQuestion>) -> Response {
    answer(plugin.related(asked).await.map(|event_id| RelatedAnswer { event_id }))
}

async fn conversation<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<EventQuestion>) -> Response {
    answer(plugin.conversation(asked).await.map(|conversation| ConversationAnswer { conversation }))
}

async fn subscription<P: Plugin>(
    State(plugin): State<Arc<P>>,
    Json(asked): Json<SubscriptionCheck>,
) -> Response {
    answer(plugin.refuses(asked).await.map(|refused| SubscriptionAnswer { refused }))
}

async fn reply<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ReplyRequest>) -> Response {
    answer(plugin.reply(asked).await)
}

async fn list_channels<P: Plugin>(
    State(plugin): State<Arc<P>>,
    Json(asked): Json<ChannelRequest>,
) -> Response {
    answer(plugin.list_channels(asked).await)
}

async fn describe_channel<P: Plugin>(
    State(plugin): State<Arc<P>>,
    Json(asked): Json<ChannelRequest>,
) -> Response {
    answer(plugin.describe_channel(asked).await)
}

async fn open_channel<P: Plugin>(
    State(plugin): State<Arc<P>>,
    Json(asked): Json<ChannelRequest>,
) -> Response {
    answer(plugin.open_channel(asked).await.map(|channel| OpenAnswer { channel }))
}

async fn post_to_channel<P: Plugin>(
    State(plugin): State<Arc<P>>,
    Json(asked): Json<PostRequest>,
) -> Response {
    answer(plugin.post(asked).await.map(|events| HookAnswer { events }))
}

fn answer(answered: Result<impl serde::Serialize, Refusal>) -> Response {
    match answered {
        Ok(answer) => Json(answer).into_response(),
        Err(Refusal(failure)) => (StatusCode::UNPROCESSABLE_ENTITY, Json(failure)).into_response(),
    }
}

impl<P: Plugin> ServerHandler for Tools<P> {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tanuki-plugin", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.0.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let context: PluginContext = context
            .meta
            .get(CONTEXT_META)
            .cloned()
            .and_then(|context| serde_json::from_value(context).ok())
            .ok_or_else(|| ErrorData::invalid_params("the call has no Tanuki context", None))?;
        let call = ToolCall {
            name: request.name.into_owned(),
            arguments: request.arguments.unwrap_or_default(),
            context,
        };

        let result = match self.0.call(call).await {
            Ok(answered) => {
                let content = match (answered.image, answered.result) {
                    (Some(image), _) => ContentBlock::image(image.data_base64, image.media_type),
                    (None, Value::String(text)) => ContentBlock::text(text),
                    (None, result) => ContentBlock::text(result.to_string()),
                };
                let mut result = CallToolResult::success(vec![content]);
                result.meta = Some(about(EVENTS_META, json!(answered.events)));
                result
            }
            Err(Refusal(failure)) => {
                let mut result = CallToolResult::error(vec![ContentBlock::text(failure.message.clone())]);
                result.meta = Some(about(FAILURE_META, json!(failure)));
                result
            }
        };
        Ok(result.into())
    }
}

fn about(name: &str, value: Value) -> MetaObject {
    MetaObject(JsonObject::from_iter([(name.to_owned(), value)]))
}
