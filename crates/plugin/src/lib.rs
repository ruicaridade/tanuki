mod call;
mod core;
#[cfg(feature = "database")]
mod database;
mod listener;
mod outcome;
mod prompts;
mod refusal;
mod routes;
mod server;

pub use async_trait::async_trait;
pub use axum::Router;
pub use call::{ToolAnswer, ToolCall, ToolImage, parse, tool};
pub use core::{BotProfile, Core, NewConnection};
#[cfg(feature = "database")]
pub use database::database;
pub use listener::Listener;
pub use outcome::WriteOutcome;
pub use prompts::render;
pub use refusal::{Refusal, Result};
pub use rmcp::model::Tool;
pub use routes::router;
pub use server::{ServeError, serve};
pub use tanuki_protocol as protocol;

use tanuki_protocol::{
    ChannelRequest, ChannelsAnswer, ComposeRequest, ComposedTurn, ConnectionCheck, DeliveryAnswer,
    DeliveryRequest, EventQuestion, HookCall, InitiatorAnswer, PluginContext, PluginConversation,
    PluginEvent, PluginOpenedChannel, PostRequest, ReplyAnswer, ReplyRequest, ResolvedTool,
    SubscriptionCheck, TokenRequest, TurnOffer, WebAnswer, WebRequest,
};
use uuid::Uuid;

#[async_trait]
pub trait Plugin: Send + Sync + 'static {
    async fn start(&self) -> Result {
        Ok(())
    }

    fn tools(&self) -> Vec<Tool> {
        Vec::new()
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        Err(Refusal::refused(format!("no tool is named {:?}", call.name)))
    }

    async fn resolve(&self, _call: ToolCall) -> Result<Option<ResolvedTool>> {
        Ok(None)
    }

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

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        Err(Refusal::refused(format!("no hook is named {:?}", call.hook)))
    }

    async fn receive(&self, _request: WebRequest) -> Result<WebAnswer> {
        Err(Refusal::refused("this plugin receives no events"))
    }

    async fn listen(&self, _listener: Listener) -> Result {
        Err(Refusal::refused("this plugin doesn't listen"))
    }

    async fn request(&self, _request: WebRequest) -> Result<WebAnswer> {
        Err(Refusal::refused("this plugin has no routes"))
    }

    async fn compose(&self, _request: ComposeRequest) -> Result<Option<ComposedTurn>> {
        Ok(None)
    }

    async fn initiator(&self, _question: EventQuestion) -> Result<InitiatorAnswer> {
        Ok(InitiatorAnswer::default())
    }

    async fn related(&self, _question: EventQuestion) -> Result<Option<Uuid>> {
        Ok(None)
    }

    async fn conversation(&self, _question: EventQuestion) -> Result<Option<PluginConversation>> {
        Ok(None)
    }

    async fn refuses(&self, _check: SubscriptionCheck) -> Result<Option<String>> {
        Ok(None)
    }

    async fn reply(&self, _request: ReplyRequest) -> Result<ReplyAnswer> {
        Err(Refusal::refused("this plugin answers no conversations"))
    }

    async fn list_channels(&self, _request: ChannelRequest) -> Result<ChannelsAnswer> {
        Ok(ChannelsAnswer::default())
    }

    async fn describe_channel(&self, _request: ChannelRequest) -> Result<ChannelsAnswer> {
        Ok(ChannelsAnswer::default())
    }

    async fn open_channel(&self, _request: ChannelRequest) -> Result<Option<PluginOpenedChannel>> {
        Ok(None)
    }

    async fn post(&self, _request: PostRequest) -> Result<Vec<PluginEvent>> {
        Err(Refusal::refused("this plugin writes to no channels"))
    }
}
