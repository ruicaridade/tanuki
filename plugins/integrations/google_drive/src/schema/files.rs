use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::schema::text::text;
use utoipa::IntoParams;

use crate::schema::{FileName, GoogleDriveComment, GoogleId, ID, WorkspacePath};

const INCOMPLETE: &str = "Google Drive has more matches or didn't search everywhere; narrow the search";
const MARKDOWN: &str = "The document's content as Markdown, which Google converts to a Google Doc";
const PDF: &str = "Save a Google Doc, Sheet or Slides file as PDF instead of Word, Excel or PowerPoint";
const CONVERT: &str = "Convert a Word, Excel, PowerPoint, CSV or text file to a Google Doc, Sheet or Slides";
const SAVE_TO: &str = "Where to save it in your workspace; defaults to drive/<file id>/<file name>";

text!(pub SearchWords(1..=500));
text!(pub Markdown(1..=500000));

#[schema]
pub enum GoogleDriveFileKind {
    Document,
    Spreadsheet,
    Presentation,
    Folder,
    Pdf,
}

#[schema]
pub struct GoogleDriveSearch {
    #[schemars(description = "Words to find in file names and contents")]
    pub text: Option<SearchWords>,
    #[schemars(description = "Text the file's name contains")]
    pub name: Option<FileName>,
    #[schemars(description = "Only files of this kind")]
    pub kind: Option<GoogleDriveFileKind>,
    #[schemars(description = "Only files directly in this folder")]
    pub folder: Option<GoogleId>,
    #[schemars(description = "Only files in this shared drive")]
    pub drive: Option<GoogleId>,
    #[serde(default = "GoogleDriveSearch::limit")]
    #[garde(range(min = 1, max = 50))]
    pub limit: usize,
}

impl GoogleDriveSearch {
    pub fn folders(name: Option<FileName>) -> Self {
        let kind = Some(GoogleDriveFileKind::Folder);
        Self { text: None, name, kind, folder: None, drive: None, limit: Self::limit() }
    }

    fn limit() -> usize {
        20
    }
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FolderFilter {
    #[serde(default)]
    #[garde(length(chars, max = 200))]
    pub search: String,
}

#[schema]
pub struct GoogleSharedDriveListItem {
    pub id: String,
    pub name: String,
}

#[schema]
pub struct GoogleDriveFileListItem {
    #[serde(skip)]
    pub version: Option<String>,
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub modified_at: Option<DateTime<Utc>>,
    pub url: Option<String>,
    pub drive: Option<String>,
    pub folder: Option<String>,
}

#[schema]
pub struct GoogleDriveSearchDetail {
    pub files: Vec<GoogleDriveFileListItem>,
    #[schemars(description = INCOMPLETE)]
    pub incomplete: bool,
}

#[schema]
pub struct GoogleDriveFileRead {
    #[schemars(description = ID)]
    pub file: GoogleId,
    #[serde(default)]
    #[schemars(description = "The character to start from, to continue reading a long file")]
    pub offset: usize,
}

#[schema]
pub struct GoogleDriveFileDetail {
    pub file: GoogleDriveFileListItem,
    pub format: String,
    pub content: String,
    pub offset: usize,
    pub next_offset: Option<usize>,
    pub length: usize,
    pub comments: Vec<GoogleDriveComment>,
    pub next_comment_cursor: Option<String>,
    pub notices: Vec<String>,
}

#[schema]
pub struct GoogleDriveFileDownload {
    #[schemars(description = ID)]
    pub file: GoogleId,
    #[schemars(description = SAVE_TO)]
    pub path: Option<WorkspacePath>,
    #[serde(default)]
    #[schemars(description = PDF)]
    pub pdf: bool,
}

#[schema]
pub struct GoogleDriveFileDownloadDetail {
    pub file: GoogleDriveFileListItem,
    pub path: String,
    pub mime_type: String,
    pub size: usize,
}

#[schema]
pub struct GoogleDriveFileUpload {
    #[schemars(description = "A file in your workspace")]
    pub path: WorkspacePath,
    #[schemars(description = "The folder to upload it to")]
    pub folder: GoogleId,
    #[schemars(description = "The name in Google Drive; defaults to the file's name")]
    pub name: Option<FileName>,
    #[serde(default)]
    #[schemars(description = CONVERT)]
    pub convert: bool,
}

#[schema]
pub struct GoogleDriveFileUpdate {
    #[schemars(description = "The Google Drive file to replace the contents of")]
    pub file: GoogleId,
    #[schemars(description = "The workspace file with its new contents")]
    pub path: WorkspacePath,
}

#[schema]
pub struct GoogleDocCreate {
    pub name: FileName,
    #[schemars(description = "The folder to create the document in")]
    pub folder: GoogleId,
    #[schemars(description = MARKDOWN)]
    pub markdown: Markdown,
}
