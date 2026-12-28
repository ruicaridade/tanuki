use std::io;

pub type Result<T = ()> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Shell(#[from] xshell::Error),
    #[error(transparent)]
    Files(#[from] io::Error),
    #[error("cargo described the workspace in a way this can't read: {0}")]
    Metadata(#[from] serde_json::Error),
    #[error("{0}")]
    Failed(String),
}

pub fn fail<T>(reason: impl Into<String>) -> Result<T> {
    Err(Error::Failed(reason.into()))
}
