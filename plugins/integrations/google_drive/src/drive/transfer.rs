use std::path::Path;

use tanuki::prelude::*;
use tanuki::services::WorkspaceFiles;
use tokio::task::spawn_blocking;

use crate::documents::{DOCX_TYPE, PDF_TYPE, PPTX_TYPE, XLSX_TYPE, edit_docx};
use crate::drive::read::PARSE_LIMIT;
use crate::drive::{Drive, require_size};
use crate::errors::{DriveError, FormatError};
use crate::google::client::ANSWER_LIMIT;
use crate::google::files::{
    DOCUMENT_TYPE, FileCreate, GOOGLE_PREFIX, PRESENTATION_TYPE, SPREADSHEET_TYPE, Upload,
};
use crate::schema::{
    GoogleDocCreate, GoogleDriveFileDownload, GoogleDriveFileDownloadDetail, GoogleDriveFileListItem,
    GoogleDriveFileUpdate, GoogleDriveFileUpload, WordEdit, WordEditDetail,
};

const UPLOAD_LIMIT: usize = 100_000_000;
const MARKDOWN_TYPE: &str = "text/markdown; charset=UTF-8";
const UNKNOWN_TYPE: &str = "application/octet-stream";

impl Drive {
    pub async fn download(
        &self,
        download: &GoogleDriveFileDownload,
        workspace: &dyn WorkspaceFiles,
    ) -> Result<GoogleDriveFileDownloadDetail> {
        let file = self.content(&download.file).await?;

        let (mime_type, extension) = match export_type(&file.mime_type) {
            Some(_) if download.pdf => (PDF_TYPE, ".pdf"),
            Some(export) => export,
            None => (file.mime_type.as_str(), ""),
        };
        let data = if !extension.is_empty() {
            self.google.export(&file.id, mime_type).await?
        } else if mime_type.starts_with(GOOGLE_PREFIX) {
            let mime_type = mime_type.to_owned();
            return Err(DriveError::Unreadable { name: file.name, mime_type }.into());
        } else {
            require_size(&file, ANSWER_LIMIT as u64)?;
            self.google.download(&file.id).await?
        };

        let path = match &download.path {
            Some(path) => path.to_string(),
            None => format!("drive/{}/{}", file.id, safe_name(&file.name, extension)),
        };
        let (mime_type, size) = (mime_type.to_owned(), data.len());
        workspace.write(&path, data.into()).await?;

        Ok(GoogleDriveFileDownloadDetail { file: file.into(), path, mime_type, size })
    }

    pub async fn upload(
        &self,
        upload: &GoogleDriveFileUpload,
        workspace: &dyn WorkspaceFiles,
    ) -> Result<GoogleDriveFileListItem> {
        let folder = self.folder(&upload.folder).await?;
        let extension = extension(&upload.path);
        let mime_type = upload.convert.then(|| converted_type(&extension)).transpose()?;
        let data = workspace.read(&upload.path, UPLOAD_LIMIT).await?;

        let name = upload.name.as_deref().unwrap_or_else(|| base_name(&upload.path));
        let file = FileCreate { name, mime_type, parents: [&folder.id] };
        let upload = Upload { data, content_type: content_type(&extension) };

        Ok(self.google.create_file(&file, upload).await?.into())
    }

    pub async fn update(
        &self,
        update: &GoogleDriveFileUpdate,
        workspace: &dyn WorkspaceFiles,
    ) -> Result<GoogleDriveFileListItem> {
        let file = self.content(&update.file).await?;
        let data = workspace.read(&update.path, UPLOAD_LIMIT).await?;
        let upload = Upload { data, content_type: content_type(&extension(&update.path)) };

        Ok(self.google.update_file(&file.id, upload).await?.into())
    }

    pub async fn create_document(&self, create: GoogleDocCreate) -> Result<GoogleDriveFileListItem> {
        let folder = self.folder(&create.folder).await?;
        let file = FileCreate { name: &create.name, mime_type: Some(DOCUMENT_TYPE), parents: [&folder.id] };
        let upload = Upload { data: create.markdown.into_inner().into(), content_type: MARKDOWN_TYPE };

        Ok(self.google.create_file(&file, upload).await?.into())
    }
}

pub async fn edit_word(
    edit: WordEdit,
    workspace: &dyn WorkspaceFiles,
    author: String,
) -> Result<WordEditDetail> {
    let replacements = edit.replacements.iter().map(|change| change.occurrences).sum();
    let tracked = edit.tracked;
    let data = workspace.read(&edit.path, PARSE_LIMIT).await?;

    let revised = spawn_blocking(move || edit_docx(&data, &edit, &author))
        .await
        .unwrap_or_else(|_| Err(FormatError::new("its contents broke the editor")))?;

    let path = format!("edited-{}.docx", Uuid::now_v7());
    workspace.write(&path, revised.into()).await?;
    Ok(WordEditDetail { path, replacements, tracked })
}

fn export_type(mime_type: &str) -> Option<(&'static str, &'static str)> {
    match mime_type {
        DOCUMENT_TYPE => Some((DOCX_TYPE, ".docx")),
        SPREADSHEET_TYPE => Some((XLSX_TYPE, ".xlsx")),
        PRESENTATION_TYPE => Some((PPTX_TYPE, ".pptx")),
        _ => None,
    }
}

fn converted_type(extension: &str) -> Result<&'static str, DriveError> {
    match extension {
        "docx" | "doc" | "odt" | "rtf" | "txt" | "md" | "html" => Ok(DOCUMENT_TYPE),
        "xlsx" | "xls" | "ods" | "csv" => Ok(SPREADSHEET_TYPE),
        "pptx" | "ppt" | "odp" => Ok(PRESENTATION_TYPE),
        "" => Err(DriveError::Conversion { extension: "these".to_owned() }),
        _ => Err(DriveError::Conversion { extension: format!(".{extension}") }),
    }
}

fn content_type(extension: &str) -> &'static str {
    match extension {
        "docx" => DOCX_TYPE,
        "xlsx" => XLSX_TYPE,
        "pptx" => PPTX_TYPE,
        "pdf" => PDF_TYPE,
        "doc" => "application/msword",
        "xls" => "application/vnd.ms-excel",
        "ppt" => "application/vnd.ms-powerpoint",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "rtf" => "application/rtf",
        "csv" => "text/csv",
        "txt" => "text/plain",
        "md" => "text/markdown",
        "html" => "text/html",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => UNKNOWN_TYPE,
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn extension(path: &str) -> String {
    let extension = Path::new(base_name(path)).extension();
    extension.map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn safe_name(name: &str, extension: &str) -> String {
    let safe = name.replace(|character: char| r#"/\:*?"<>|"#.contains(character) || character < ' ', "_");
    let safe = match safe.trim().trim_start_matches('.') {
        "" => "file",
        name => name,
    };

    if safe.to_lowercase().ends_with(extension) { safe.to_owned() } else { format!("{safe}{extension}") }
}
