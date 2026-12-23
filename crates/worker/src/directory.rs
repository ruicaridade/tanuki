use std::fs::Permissions;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tempfile::TempDir;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DirectoryError {
    #[error("the conversation's directory is a symbolic link")]
    Symlink,
    #[error("the conversation's directory couldn't be made: {0}")]
    Io(#[from] io::Error),
}

pub fn directory(root: &Path, session: &str) -> Result<PathBuf, DirectoryError> {
    let folder = std::path::absolute(root)?.join(hex::encode(Sha256::digest(session)));

    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder)?;

    if folder.symlink_metadata()?.is_symlink() {
        return Err(DirectoryError::Symlink);
    }

    Ok(folder)
}

pub fn temporary() -> io::Result<TempDir> {
    tempfile::Builder::new().prefix("tanuki-").permissions(Permissions::from_mode(0o700)).tempdir()
}
