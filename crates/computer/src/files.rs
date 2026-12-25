use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions, OpenOptionsExt, Permissions, PermissionsExt};
use cap_tempfile::TempFile;
use rustix::fs::OFlags;
use tanuki_protocol::{FileRead, FileWrite};
use tokio::task::spawn_blocking;

use crate::error::{ComputerError, Result};

const FILE_MODE: u32 = 0o644;

#[derive(Clone)]
pub struct Files {
    home: Arc<Folder>,
    temporary: Arc<Folder>,
}

struct Folder {
    path: PathBuf,
    opened: Dir,
}

impl Files {
    pub fn open(home: &Path, temporary: &Path) -> io::Result<Self> {
        Ok(Self { home: Folder::open(home)?, temporary: Folder::open(temporary)? })
    }

    pub async fn read(&self, wanted: FileRead) -> Result<Bytes> {
        let files = self.clone();

        blocking(move || {
            let (folder, path) = files.place(&wanted.path)?;
            let mut options = OpenOptions::new();
            options.read(true).custom_flags(OFlags::NONBLOCK.bits().cast_signed());
            let file = folder.open_with(path, &options).map_err(|error| files.explain(error))?;

            if !file.metadata()?.is_file() {
                return Err(not_a_file());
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

    pub async fn write(&self, target: FileWrite, content: Bytes) -> Result<()> {
        let files = self.clone();

        blocking(move || {
            let (folder, path) = files.place(&target.path)?;
            let name = path.file_name().ok_or_else(not_a_file)?;
            let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
            let parent = parent.map_or_else(
                || folder.try_clone(),
                |parent| {
                    folder.create_dir_all(parent)?;
                    folder.open_dir(parent)
                },
            );
            let parent = parent.map_err(|error| files.explain(error))?;

            if parent.is_dir(name) {
                return Err(not_a_file());
            }
            if target.keep && parent.symlink_metadata(name).is_ok() {
                return Ok(());
            }

            let mut fresh = TempFile::new(&parent)?;
            fresh.write_all(&content)?;
            fresh.as_file().set_permissions(Permissions::from_mode(FILE_MODE))?;
            fresh.replace(name)?;
            Ok(())
        })
        .await
    }

    fn place<'path>(&self, path: &'path str) -> Result<(&Dir, &'path Path)> {
        let path = Path::new(path);
        if path.is_relative() {
            return Ok((&self.home.opened, path));
        }

        [&self.home, &self.temporary]
            .into_iter()
            .find_map(|folder| Some((&folder.opened, path.strip_prefix(&folder.path).ok()?)))
            .ok_or_else(|| self.outside())
    }

    fn explain(&self, error: io::Error) -> ComputerError {
        match error.kind() {
            io::ErrorKind::NotFound => ComputerError::Missing,
            io::ErrorKind::PermissionDenied | io::ErrorKind::AlreadyExists | io::ErrorKind::NotADirectory => {
                self.outside()
            }
            _ => error.into(),
        }
    }

    fn outside(&self) -> ComputerError {
        let (home, temporary) = (self.home.path.display(), self.temporary.path.display());
        ComputerError::Refused(format!("it isn't a file in {home} or {temporary} that can be opened"))
    }
}

impl Folder {
    fn open(path: &Path) -> io::Result<Arc<Self>> {
        let opened = Dir::open_ambient_dir(path, ambient_authority())?;
        Ok(Arc::new(Self { path: path.to_owned(), opened }))
    }
}

pub async fn blocking<Value: Send + 'static>(
    work: impl FnOnce() -> Result<Value> + Send + 'static,
) -> Result<Value> {
    spawn_blocking(work).await.map_err(|_| io::Error::other("the work stopped"))?
}

fn not_a_file() -> ComputerError {
    ComputerError::Refused("it isn't a file".to_owned())
}
