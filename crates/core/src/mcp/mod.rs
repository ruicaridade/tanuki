mod executor;
mod gateway;
mod integration;
mod server;
mod toolbox;

pub use gateway::{Called, call_tool, list_tools, survey};
pub use integration::McpIntegration;
pub use server::{TurnToolServer, handshake, unknown_tool};
pub use toolbox::{BoundTool, ToolLimit, ToolOffer, Toolbox};

use tanuki::error::Failure;

#[derive(Debug, thiserror::Error, Failure)]
pub enum McpToolError {
    #[error("{reason}")]
    #[failure(name = "ToolDefinitionError")]
    Definition { reason: String },
    #[error("{reason}")]
    #[failure(name = "GatewayError")]
    Gateway { reason: &'static str },
}
