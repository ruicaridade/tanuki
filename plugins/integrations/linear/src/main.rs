use tanuki_linear::Linear;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Linear::default()).await
}
