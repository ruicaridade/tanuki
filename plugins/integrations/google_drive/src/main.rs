use tanuki_google_drive::GoogleDrive;
use tanuki_plugin::{ServeError, serve};

#[tokio::main]
async fn main() -> Result<(), ServeError> {
    serve(GoogleDrive::default()).await
}
