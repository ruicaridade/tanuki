mod bots;
mod connections;
mod controls;
mod events;
mod health;
mod mcp;
mod messages;
mod skills;
mod statuses;
mod subscriptions;
mod teams;
mod users;

use tanuki::http::OpenApiRouter;

pub use health::{PROBES, router as probes};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .merge(bots::router())
        .merge(connections::router())
        .merge(controls::router())
        .merge(events::router())
        .merge(health::router())
        .merge(mcp::router())
        .merge(messages::router())
        .merge(skills::router())
        .merge(statuses::router())
        .merge(subscriptions::router())
        .merge(teams::router())
        .merge(users::router())
}
