mod comments;
mod read;
mod search;
mod transfer;

pub use transfer::{Created, edit_word};

use reqwest::StatusCode;

use crate::errors::{DriveError, GoogleError, Result};
use crate::google::files::File;
use crate::google::{Google, GoogleClients};
use crate::schema::{Assignment, GoogleDriveBotSettings, GoogleSharedDriveListItem};

pub struct Drive {
    google: Google,
    settings: GoogleDriveBotSettings,
}

impl Drive {
    pub fn open(clients: &GoogleClients, assignment: Assignment) -> Self {
        let google = clients.open(assignment.connection);
        Self { google, settings: assignment.bot_settings }
    }

    pub async fn list_drives(&self) -> Result<Vec<GoogleSharedDriveListItem>> {
        let drives = self.google.list_drives().await?.into_iter();
        let visible = drives.filter(|drive| self.settings.allows(Some(&drive.id)));

        Ok(visible.map(|drive| GoogleSharedDriveListItem { id: drive.id, name: drive.name }).collect())
    }

    pub async fn folder(&self, folder_id: &str) -> Result<File> {
        let folder = self.resolve(folder_id).await?;

        if !folder.is_folder() {
            return Err(DriveError::NotFolder { name: folder.name }.into());
        }

        Ok(folder)
    }

    pub async fn content(&self, file_id: &str) -> Result<File> {
        let file = self.resolve(file_id).await?;

        if file.is_folder() {
            return Err(DriveError::FolderRead { name: file.name }.into());
        }

        Ok(file)
    }

    pub async fn resolve(&self, file_id: &str) -> Result<File> {
        let file = self.file(file_id).await?;

        match file.shortcut_target() {
            Some(target) => self.file(target).await,
            None => Ok(file),
        }
    }

    async fn file(&self, file_id: &str) -> Result<File> {
        let found = match self.google.get_file(file_id).await {
            Err(error) if error.status_code() == Some(StatusCode::NOT_FOUND) => None,
            answer => Some(answer.map_err(GoogleError::before_writing)?),
        };
        let visible = found.filter(|file| self.settings.allows(file.drive_id.as_deref()));

        Ok(visible.ok_or_else(|| DriveError::FileUnavailable { file: file_id.to_owned() })?)
    }
}

fn require_size(file: &File, limit: u64) -> Result<(), DriveError> {
    match file.size() {
        Some(size) if size > limit => Err(DriveError::FileTooLarge { name: file.name.clone(), size, limit }),
        _ => Ok(()),
    }
}
