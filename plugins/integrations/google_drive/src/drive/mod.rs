mod comments;
mod read;
mod search;
mod transfer;

pub use transfer::edit_word;

use reqwest::StatusCode;
use tanuki::plugin::integration::delivery_target;
use tanuki::prelude::*;
use tanuki::schema::Invalid;
use tanuki::turn::{ResourceFact, ResourceRule, ToolRequirements};

use crate::errors::{DriveError, GoogleError};
use crate::google::files::File;
use crate::google::{Google, GoogleClients};
use crate::schema::{GoogleDriveBotSettings, GoogleId, GoogleSharedDriveListItem};
use crate::{GoogleDrive, NAME};

pub struct Drive {
    google: Google,
    settings: GoogleDriveBotSettings,
}

impl Drive {
    pub fn open(clients: &GoogleClients, connection: ActiveConnection<GoogleDrive>) -> Arc<Self> {
        let google = clients.open(connection.id, connection.credential, &connection.settings);
        Arc::new(Self { google, settings: connection.bot_settings })
    }

    pub async fn list_drives(&self) -> Result<Vec<GoogleSharedDriveListItem>> {
        let drives = self.google.list_drives().await?.into_iter();
        let visible = drives.filter(|drive| self.settings.allows(Some(&drive.id)));

        Ok(visible.map(|drive| GoogleSharedDriveListItem { id: drive.id, name: drive.name }).collect())
    }

    pub fn requirements(self: &Arc<Self>, argument: &str) -> ToolRequirements {
        let drive = self.clone();
        let allowed = self.settings.drives.iter().map(ToString::to_string).collect();
        let rule = ResourceRule {
            argument: argument.to_owned(),
            lookup: Arc::new(move |reference| {
                let drive = drive.clone();
                Box::pin(async move { drive.locate(&reference).await })
            }),
            values: (!self.settings.all_drives).then_some(allowed),
            different_from: None,
        };

        ToolRequirements { resource: Some(rule), ..ToolRequirements::default() }
    }

    async fn locate(&self, reference: &str) -> Result<ResourceFact> {
        let reference: GoogleId = reference.parse().map_err(|reason: String| Invalid::new("file", reason))?;
        let file = self.google.get_file(&reference).await?;
        let source = file.drive_id.clone().unwrap_or_default();
        let target = match file.shortcut_target() {
            Some(target) => self.google.get_file(target).await?,
            None => file,
        };

        Ok(ResourceFact {
            identity: target.id,
            scope: target.drive_id.unwrap_or_default(),
            additional_scopes: vec![source],
        })
    }

    async fn folder(&self, folder_id: &str) -> Result<File> {
        let folder = self.resolve(folder_id).await?;

        if !folder.is_folder() {
            return Err(DriveError::NotFolder { name: folder.name }.into());
        }

        Ok(folder)
    }

    async fn content(&self, file_id: &str) -> Result<File> {
        let file = self.resolve(file_id).await?;

        if file.is_folder() {
            return Err(DriveError::FolderRead { name: file.name }.into());
        }

        Ok(file)
    }

    async fn resolve(&self, file_id: &str) -> Result<File> {
        let file = self.file(file_id).await?;

        match file.shortcut_target() {
            Some(target) => self.file(target).await,
            None => Ok(file),
        }
    }

    async fn file(&self, file_id: &str) -> Result<File> {
        let found = match self.google.get_file(file_id).await {
            Err(error) if error.status_code() == Some(StatusCode::NOT_FOUND) => None,
            answer => Some(answer?),
        };
        let visible = found.filter(|file| self.settings.allows(file.drive_id.as_deref()));

        Ok(visible.ok_or_else(|| DriveError::FileUnavailable { file: file_id.to_owned() })?)
    }
}

#[provider]
async fn delivery_drive(scope: Scope, clients: Dep<GoogleClients>) -> Result<Arc<Drive>> {
    let (_, connection) = delivery_target(NAME, &scope).await?;
    Ok(Drive::open(&clients, connection))
}

fn require_size(file: &File, limit: u64) -> Result<(), DriveError> {
    match file.size() {
        Some(size) if size > limit => Err(DriveError::FileTooLarge { name: file.name.clone(), size, limit }),
        _ => Ok(()),
    }
}

fn is_unreadable(error: &Error) -> bool {
    error.is::<DriveError>() || error.find::<GoogleError>().is_some_and(GoogleError::is_request)
}
