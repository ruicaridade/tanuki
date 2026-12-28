use tanuki_imessage::Imessage;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(Imessage::new()?).await
}
