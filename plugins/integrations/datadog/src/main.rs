use tanuki_datadog::Datadog;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Datadog::default()).await
}
