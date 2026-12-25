use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use tokio::fs;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct Homes(PathBuf);

impl Homes {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self(folder.into())
    }

    pub fn of(&self, bot: Uuid) -> PathBuf {
        self.0.join(bot.to_string())
    }

    pub async fn open(&self, bot: Uuid) -> io::Result<PathBuf> {
        let home = self.of(bot);
        fs::create_dir_all(&home).await?;
        fs::set_permissions(&home, PermissionsExt::from_mode(0o700)).await?;
        Ok(home)
    }

    pub async fn erase(&self, bot: Uuid) -> io::Result<()> {
        match fs::remove_dir_all(self.of(bot)).await {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            erased => erased,
        }
    }
}
