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
    CONTEXT_META, ConnectionCheck, DeliveryRequest, EVENTS_META, FAILURE_META, LARGEST_PLUGIN_MESSAGE,
    PluginContext, TokenAnswer, TokenRequest,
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
        .route("/check", post(check::<P>))
        .route("/token", post(token::<P>))
        .route("/deliver", post(deliver::<P>))
        .route("/mcp", any_service(tools))
        .layer(DefaultBodyLimit::max(LARGEST_PLUGIN_MESSAGE))
        .with_state(plugin)
}

async fn turn<P: Plugin>(State(plugin): State<Arc<P>>, Json(context): Json<PluginContext>) -> Response {
    answer(plugin.turn(context).await)
}

async fn check<P: Plugin>(State(plugin): State<Arc<P>>, Json(asked): Json<ConnectionCheck>) -> Response {
    answer(plugin.check(asked).await.map(|()| JsonObject::new()))
}

async fn token<P: Plugin>(State(plugin): State<Arc<P>>, Json(request): Json<TokenRequest>) -> Response {
    answer(plugin.token(request).await.map(|token| TokenAnswer { token }))
}

async fn deliver<P: Plugin>(State(plugin): State<Arc<P>>, Json(delivery): Json<DeliveryRequest>) -> Response {
    answer(plugin.deliver(delivery).await)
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
                let text = match answered.result {
                    Value::String(text) => text,
                    result => result.to_string(),
                };
                let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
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
