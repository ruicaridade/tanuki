use tanuki_composio::Composio;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Composio::default()).await
}
