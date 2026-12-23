use reqwest::StatusCode;
use tanuki::prelude::*;
use tokio::sync::Semaphore;
use tokio::task::spawn_blocking;

use crate::documents::{self, Extract};
use crate::drive::{Drive, require_size};
use crate::errors::{DriveError, FormatError, GoogleError};
use crate::google::documents::DocumentView;
use crate::google::files::{DOCUMENT_TYPE, File, PRESENTATION_TYPE, SPREADSHEET_TYPE};
use crate::schema::{GoogleDriveFileDetail, GoogleDriveFileRead};

pub const PARSE_LIMIT: usize = 25_000_000;
const PARSED_AT_ONCE: usize = 4;
const READ_LIMIT: usize = 40_000;
const HIDDEN_THREADS: &str =
    "Google didn't return the discussion on suggested changes, so only the changes themselves show";
const HIDDEN_SUGGESTIONS: &str = "Google withholds suggested changes from this connection's access level, \
    so the text shows none; comments are still listed";

static PARSING: Semaphore = Semaphore::const_new(PARSED_AT_ONCE);

impl Drive {
    pub async fn read(&self, read: &GoogleDriveFileRead) -> Result<GoogleDriveFileDetail> {
        let file = self.content(&read.file).await?;
        let extract = self.extract(&file).await?;
        let (comments, next_comment_cursor) = match read.offset {
            0 => self.comment_page(&file, extract.comments, None).await?,
            _ => (Vec::new(), None),
        };

        let length = extract.text.chars().count();
        let end = read.offset.saturating_add(READ_LIMIT);

        Ok(GoogleDriveFileDetail {
            file: file.into(),
            format: extract.format,
            content: extract.text.chars().skip(read.offset).take(READ_LIMIT).collect(),
            offset: read.offset,
            next_offset: (end < length).then_some(end),
            length,
            comments,
            next_comment_cursor,
            notices: extract.notices,
        })
    }

    pub(super) async fn extract(&self, file: &File) -> Result<Extract> {
        match file.mime_type.as_str() {
            DOCUMENT_TYPE => Ok(self.extract_document(&file.id).await?),
            SPREADSHEET_TYPE => {
                let spreadsheet = self.google.get_spreadsheet(&file.id).await?;
                parse(file, move || documents::read_spreadsheet(spreadsheet)).await
            }
            PRESENTATION_TYPE => {
                Ok(documents::read_presentation(&self.google.get_presentation(&file.id).await?))
            }
            mime_type => self.extract_download(file, mime_type).await,
        }
    }

    async fn extract_download(&self, file: &File, mime_type: &str) -> Result<Extract> {
        let parser = documents::parser(mime_type);

        if parser.is_none() && !is_text(mime_type) {
            let (name, mime_type) = (file.name.clone(), mime_type.to_owned());
            return Err(DriveError::Unreadable { name, mime_type }.into());
        }

        require_size(file, PARSE_LIMIT as u64)?;
        let data = self.google.download(&file.id).await?;

        match parser {
            Some(parser) => parse(file, move || parser(data)).await,
            None => Ok(Extract::new(mime_type, String::from_utf8_lossy(&data))),
        }
    }

    async fn extract_document(&self, file_id: &str) -> Result<Extract, GoogleError> {
        let refused = |error: &GoogleError, statuses: &[StatusCode]| {
            error.status_code().is_some_and(|status| statuses.contains(&status))
        };

        match self.google.get_document(file_id, DocumentView::Threads).await {
            Err(error) if refused(&error, &[StatusCode::BAD_REQUEST, StatusCode::FORBIDDEN]) => {}
            answer => return Ok(documents::read_document(&answer?)),
        }

        match self.google.get_document(file_id, DocumentView::Suggestions).await {
            Err(error) if refused(&error, &[StatusCode::FORBIDDEN]) => {}
            answer => return Ok(documents::read_document(&answer?).noticed(HIDDEN_THREADS)),
        }

        let document = self.google.get_document(file_id, DocumentView::Preview).await?;
        Ok(documents::read_document(&document).noticed(HIDDEN_SUGGESTIONS))
    }
}

async fn parse(
    file: &File,
    read: impl FnOnce() -> Result<Extract, FormatError> + Send + 'static,
) -> Result<Extract> {
    let _permit = PARSING.acquire().await.expect("nothing closes the semaphore");
    let parsed = spawn_blocking(read).await;
    let parsed = parsed.unwrap_or_else(|_| Err(FormatError::new("its contents broke the reader")));

    Ok(parsed.map_err(|reason| DriveError::Parse { name: file.name.clone(), reason })?)
}

fn is_text(mime_type: &str) -> bool {
    let structured = matches!(
        mime_type,
        "application/json"
            | "application/xml"
            | "application/yaml"
            | "application/x-yaml"
            | "application/javascript"
            | "application/sql"
    );
    structured || mime_type.starts_with("text/")
}
