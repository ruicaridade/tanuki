mod local;
mod share;

pub use local::LocalFiles;
pub use share::{Shared, share};

use std::io;

use async_trait::async_trait;
use bytes::Bytes;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("it must be a path inside the workspace")]
    Outside,
    #[error("it isn't a file")]
    NotAFile,
    #[error("it's larger than {0} bytes")]
    TooLarge(usize),
    #[error("it doesn't exist")]
    Missing,
    #[error("{0}")]
    Io(io::Error),
    #[error("it couldn't be read or written")]
    Failed,
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            _ => Self::Io(error),
        }
    }
}

#[async_trait]
pub trait WorkspaceFiles: Send + Sync {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes, FileError>;

    async fn write(&self, path: &str, content: Bytes) -> Result<(), FileError>;

    async fn exists(&self, path: &str) -> Result<bool, FileError>;
}
