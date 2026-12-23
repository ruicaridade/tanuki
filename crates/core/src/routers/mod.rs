mod events;
mod health;
mod mcp;
mod messages;

use tanuki::http::OpenApiRouter;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .merge(health::router())
        .merge(mcp::router())
        .merge(messages::router())
        .merge(events::router())
}
