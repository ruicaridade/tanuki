use tanuki_plugin::{ServeError, serve};
use tanuki_telegram::Telegram;

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Telegram::new()?).await
}
