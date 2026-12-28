use tanuki_github::Github;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Github::load()?).await
}
