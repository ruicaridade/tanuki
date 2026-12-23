use std::cmp::Reverse;

use tanuki::prelude::*;

use crate::documents::PDF_TYPE;
use crate::drive::Drive;
use crate::errors::DriveError;
use crate::google::files::{DOCUMENT_TYPE, FOLDER_TYPE, Listing, PRESENTATION_TYPE, SPREADSHEET_TYPE};
use crate::schema::{GoogleDriveFileKind, GoogleDriveSearch, GoogleDriveSearchDetail};

const RECENT_FIRST: &str = "modifiedTime desc";

impl Drive {
    pub async fn search(&self, search: &GoogleDriveSearch) -> Result<GoogleDriveSearchDetail> {
        let mut clauses = vec!["trashed = false".to_owned()];
        let mut drives = self.searchable_drives(search.drive.as_deref())?;

        if let Some(text) = &search.text {
            clauses.push(format!("fullText contains {}", quote(text)));
        }

        if let Some(name) = &search.name {
            clauses.push(format!("name contains {}", quote(name)));
        }

        if let Some(kind) = &search.kind {
            clauses.push(format!("mimeType = {}", quote(mime_type(kind))));
        }

        if let Some(folder) = &search.folder {
            let folder = self.folder(folder).await?;

            if let Some(drive) = &search.drive
                && folder.drive_id.as_deref() != Some(drive)
            {
                let drive = drive.to_string();
                return Err(DriveError::FolderOutsideDrive { name: folder.name, drive }.into());
            }

            clauses.push(format!("{} in parents", quote(&folder.id)));
            drives = vec![folder.drive_id];
        }

        self.list(&clauses.join(" and "), &drives, search).await
    }

    async fn list(
        &self,
        query: &str,
        drives: &[Option<String>],
        search: &GoogleDriveSearch,
    ) -> Result<GoogleDriveSearchDetail> {
        let order_by = search.text.is_none().then_some(RECENT_FIRST);
        let mut files = Vec::new();
        let mut incomplete = false;

        for drive in drives {
            let listing = Listing { query, drive: drive.as_deref(), order_by, page_size: search.limit };
            let found = self.google.list_files(&listing).await?;

            files.extend(found.files);
            incomplete |= found.incomplete;
        }

        files.retain(|file| self.settings.allows(file.drive_id.as_deref()));

        if order_by.is_some() {
            files.sort_by_key(|file| Reverse(file.modified_time));
        }

        incomplete |= files.len() > search.limit;
        let files = files.into_iter().take(search.limit).map(Into::into).collect();
        Ok(GoogleDriveSearchDetail { files, incomplete })
    }

    fn searchable_drives(&self, requested: Option<&str>) -> Result<Vec<Option<String>>, DriveError> {
        if let Some(drive) = requested {
            if !self.settings.allows(requested) {
                return Err(DriveError::DriveNotAllowed { drive: drive.to_owned() });
            }

            return Ok(vec![Some(drive.to_owned())]);
        }

        if self.settings.all_drives {
            return Ok(vec![None]);
        }

        let mut drives: Vec<_> = self.settings.drives.iter().map(|drive| Some(drive.to_string())).collect();
        drives.sort_unstable();
        drives.dedup();
        Ok(drives)
    }
}

fn mime_type(kind: &GoogleDriveFileKind) -> &'static str {
    match kind {
        GoogleDriveFileKind::Document => DOCUMENT_TYPE,
        GoogleDriveFileKind::Spreadsheet => SPREADSHEET_TYPE,
        GoogleDriveFileKind::Presentation => PRESENTATION_TYPE,
        GoogleDriveFileKind::Folder => FOLDER_TYPE,
        GoogleDriveFileKind::Pdf => PDF_TYPE,
    }
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\\', r"\\").replace('\'', r"\'"))
}
