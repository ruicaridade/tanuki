mod bots;
mod connections;
mod controls;
mod events;
mod health;
mod mcp;
mod messages;
mod models;
mod settings;
mod skills;
mod statuses;
mod subscriptions;
mod system;
mod teams;
mod templates;
mod users;

use tanuki::http::Router;

pub use health::{PROBES, router as probes};

pub fn router() -> Router {
    Router::new()
        .merge(bots::router())
        .merge(connections::router())
        .merge(controls::router())
        .merge(events::router())
        .merge(health::router())
        .merge(mcp::router())
        .merge(messages::router())
        .merge(models::router())
        .merge(settings::router())
        .merge(skills::router())
        .merge(statuses::router())
        .merge(subscriptions::router())
        .merge(system::router())
        .merge(teams::router())
        .merge(templates::router())
        .merge(users::router())
}
