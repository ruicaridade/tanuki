use tanuki_plugin::{ServeError, serve};
use tanuki_slack::Slack;

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Slack::connect()?).await
}
