use async_trait::async_trait;
use bytes::Bytes;
use tanuki::Result;
use tanuki::db::Db;
use tanuki::error::Failure;
use tanuki::events::MessageFile;
use tanuki::scope::Service;
use tanuki::services::MessageFiles;

use crate::queries::message_file as queries;

#[derive(Debug, thiserror::Error, Failure)]
pub enum MessageFileError {
    #[error("the file {name:?} was kept too long and is gone")]
    #[failure(name = "MessageFileGoneError", permanent, unwritten)]
    Gone { name: String },
}

#[derive(Service)]
#[service(dyn MessageFiles)]
pub struct MessageFileService {
    db: Db,
}

#[async_trait]
impl MessageFiles for MessageFileService {
    async fn read(&self, file: &MessageFile) -> Result<Bytes> {
        let content = queries::find_message_file(&self.db, file.id).await?;
        Ok(content.ok_or_else(|| MessageFileError::Gone { name: file.name.clone() })?.into())
    }

    async fn delete(&self, files: &[MessageFile]) -> Result {
        let ids: Vec<_> = files.iter().map(|file| file.id).collect();
        queries::delete_message_files(&self.db, &ids).await
    }
}
