use std::fs::{self, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use bytes::Bytes;
use tanuki_protocol::{FileRead, FileWrite};
use tokio::task::spawn_blocking;

use crate::error::{ComputerError, Result};

const FILE_MODE: u32 = 0o644;

pub async fn read(home: PathBuf, wanted: FileRead) -> Result<Bytes> {
    blocking(move || {
        let file = fs::File::open(home.join(&wanted.path)).map_err(missing)?;
        let details = file.metadata()?;

        if !details.is_file() {
            return Err(ComputerError::Refused("it isn't a file".to_owned()));
        }

        let mut content = Vec::new();
        file.take(wanted.limit as u64 + 1).read_to_end(&mut content)?;
        if content.len() > wanted.limit {
            return Err(ComputerError::Refused(format!("it's larger than {} bytes", wanted.limit)));
        }

        Ok(content.into())
    })
    .await
}

pub async fn write(home: PathBuf, target: FileWrite, content: Bytes) -> Result<()> {
    blocking(move || {
        let path = home.join(&target.path);

        if path.is_dir() {
            return Err(ComputerError::Refused("it isn't a file".to_owned()));
        }
        if target.keep && path.exists() {
            return Ok(());
        }

        replace(&path, &content, FILE_MODE)?;
        Ok(())
    })
    .await
}

pub fn replace(path: &Path, content: &[u8], mode: u32) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;

    let mut partial = tempfile::Builder::new()
        .prefix(".")
        .suffix(".partial")
        .permissions(Permissions::from_mode(mode))
        .tempfile_in(folder)?;
    partial.write_all(content)?;
    partial.persist(path).map_err(|failure| failure.error)?;

    Ok(())
}

pub async fn blocking<Value: Send + 'static>(
    work: impl FnOnce() -> Result<Value> + Send + 'static,
) -> Result<Value> {
    spawn_blocking(work).await.map_err(|_| io::Error::other("the work stopped"))?
}

fn missing(error: io::Error) -> ComputerError {
    match error.kind() {
        io::ErrorKind::NotFound => ComputerError::Missing,
        _ => error.into(),
    }
}
