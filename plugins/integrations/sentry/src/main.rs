use tanuki_plugin::{ServeError, serve};
use tanuki_sentry::Sentry;

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Sentry::from_environment()?).await
}
