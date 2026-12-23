use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use async_trait::async_trait;
use bytes::Bytes;
use tokio::task::spawn_blocking;

use crate::boundary::within;
use crate::files::{FileError, WorkspaceFiles};

const FILE_MODE: u32 = 0o666;

pub struct LocalFiles {
    root: PathBuf,
}

impl LocalFiles {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    async fn at<Value: Send + 'static>(
        &self,
        path: &str,
        work: impl FnOnce(&Path) -> Result<Value, FileError> + Send + 'static,
    ) -> Result<Value, FileError> {
        let (root, path) = (self.root.clone(), PathBuf::from(path));
        let confined = move || within(&[], &[&root], || work(&contained(&root, &path)?));

        spawn_blocking(confined).await.map_err(|_| FileError::Failed)?
    }
}

#[async_trait]
impl WorkspaceFiles for LocalFiles {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes, FileError> {
        self.at(path, move |target| {
            let details = target.metadata()?;

            if !details.is_file() {
                return Err(FileError::NotAFile);
            }
            if details.len() > limit as u64 {
                return Err(FileError::TooLarge(limit));
            }

            Ok(fs::read(target)?.into())
        })
        .await
    }

    async fn write(&self, path: &str, content: Bytes) -> Result<(), FileError> {
        self.at(path, move |target| {
            if target.exists() && !target.is_file() {
                return Err(FileError::NotAFile);
            }

            let folder = target.parent().ok_or(FileError::Outside)?;
            fs::create_dir_all(folder)?;

            let mut partial = tempfile::Builder::new()
                .prefix(".")
                .suffix(".partial")
                .permissions(Permissions::from_mode(FILE_MODE))
                .tempfile_in(folder)?;
            partial.write_all(&content)?;
            partial.persist(target).map_err(|failure| failure.error)?;

            Ok(())
        })
        .await
    }

    async fn exists(&self, path: &str) -> Result<bool, FileError> {
        self.at(path, |target| Ok(target.try_exists()?)).await
    }
}

fn contained(root: &Path, path: &Path) -> Result<PathBuf, FileError> {
    let root = root.canonicalize()?;
    let target = resolved(&root.join(path))?;

    if target == root || !target.starts_with(&root) {
        return Err(FileError::Outside);
    }

    Ok(target)
}

fn resolved(path: &Path) -> Result<PathBuf, FileError> {
    match path.canonicalize() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        outcome => return Ok(outcome?),
    }

    let dangling = path.symlink_metadata().is_ok();
    let (Some(folder), Some(Component::Normal(name)), false) =
        (path.parent(), path.components().next_back(), dangling)
    else {
        return Err(FileError::Outside);
    };

    Ok(resolved(folder)?.join(name))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[tokio::test]
    async fn a_file_swapped_for_a_link_stays_closed() {
        let (outside, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "secret").unwrap();
        fs::write(folder.path().join("note.txt"), "note").unwrap();
        let files = LocalFiles::new(folder.path().to_owned());

        let swapped = files.at("note.txt", move |target| {
            fs::remove_file(target)?;
            symlink(&secret, target)?;
            Ok(fs::read(target)?)
        });

        assert!(
            matches!(swapped.await, Err(FileError::Io(error)) if error.kind() == io::ErrorKind::PermissionDenied)
        );
    }
}
