mod bots;
mod connections;
mod controls;
mod skills;
mod subscriptions;
mod users;

use tanuki::http::OpenApiRouter;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .merge(bots::router())
        .merge(connections::router())
        .merge(controls::router())
        .merge(skills::router())
        .merge(subscriptions::router())
        .merge(users::router())
}
