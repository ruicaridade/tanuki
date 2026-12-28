mod call;
mod outcome;
mod prompts;
mod refusal;
mod routes;
mod server;

pub use async_trait::async_trait;
pub use axum::Router;
pub use call::{ToolAnswer, ToolCall, parse, tool};
pub use outcome::WriteOutcome;
pub use prompts::render;
pub use refusal::{Refusal, Result};
pub use rmcp::model::Tool;
pub use routes::router;
pub use server::{ServeError, serve};
pub use tanuki_protocol as protocol;

use tanuki_protocol::{ConnectionCheck, DeliveryRequest, PluginContext, TokenRequest, TurnOffer};

use crate::protocol::DeliveryAnswer;

#[async_trait]
pub trait Plugin: Send + Sync + 'static {
    fn tools(&self) -> Vec<Tool>;

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer>;

    async fn turn(&self, _context: PluginContext) -> Result<TurnOffer> {
        Ok(TurnOffer::default())
    }

    async fn check(&self, _connection: ConnectionCheck) -> Result {
        Err(Refusal::permanent("this plugin can't check a connection"))
    }

    async fn token(&self, _request: TokenRequest) -> Result<Option<String>> {
        Ok(None)
    }

    async fn deliver(&self, _delivery: DeliveryRequest) -> Result<DeliveryAnswer> {
        Ok(DeliveryAnswer::default())
    }
}
