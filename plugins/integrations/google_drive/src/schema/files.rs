use chrono::{DateTime, Utc};
use garde::Validate;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tanuki_plugin::{Refusal, Result};

use crate::schema::text::text;
use crate::schema::{FileName, GoogleDriveComment, GoogleId, ID, WorkspacePath};

const MARKDOWN: &str = "The document's content as Markdown, which Google converts to a Google Doc";
const PDF: &str = "Save a Google Doc, Sheet or Slides file as PDF instead of Word, Excel or PowerPoint";
const CONVERT: &str = "Convert a Word, Excel, PowerPoint, CSV or text file to a Google Doc, Sheet or Slides";
const SAVE_TO: &str = "Where to save it in your workspace; defaults to drive/<file id>/<file name>";

text!(pub SearchWords(1..=500));
text!(pub Markdown(1..=500000));

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GoogleDriveFileKind {
    Document,
    Spreadsheet,
    Presentation,
    Folder,
    Pdf,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct FolderFilter {
    #[serde(default)]
    #[garde(length(chars, max = 200))]
    pub search: String,
}

#[derive(Serialize)]
pub struct GoogleSharedDriveListItem {
    pub id: String,
    pub name: String,
}

#[derive(Serialize)]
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

#[derive(Serialize)]
pub struct GoogleDriveSearchDetail {
    pub files: Vec<GoogleDriveFileListItem>,
    pub incomplete: bool,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveFileRead {
    #[schemars(description = ID)]
    pub file: GoogleId,
    #[serde(default)]
    #[schemars(description = "The character to start from, to continue reading a long file")]
    pub offset: usize,
}

#[derive(Serialize)]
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

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveFileDownload {
    #[schemars(description = ID)]
    pub file: GoogleId,
    #[schemars(description = SAVE_TO)]
    pub path: Option<WorkspacePath>,
    #[serde(default)]
    #[schemars(description = PDF)]
    pub pdf: bool,
}

#[derive(Serialize)]
pub struct GoogleDriveFileDownloadDetail {
    pub file: GoogleDriveFileListItem,
    pub path: String,
    pub mime_type: String,
    pub size: usize,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDriveFileUpdate {
    #[schemars(description = "The Google Drive file to replace the contents of")]
    pub file: GoogleId,
    #[schemars(description = "The workspace file with its new contents")]
    pub path: WorkspacePath,
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GoogleDocCreate {
    pub name: FileName,
    #[schemars(description = "The folder to create the document in")]
    pub folder: GoogleId,
    #[schemars(description = MARKDOWN)]
    pub markdown: Markdown,
}

impl GoogleDocCreate {
    pub fn prepare(name: String, folder: String, markdown: String) -> Result<Map<String, Value>> {
        FileName::try_from(name.clone()).map_err(|reason| invalid("name", &reason))?;
        GoogleId::try_from(folder.clone()).map_err(|reason| invalid("folder", &reason))?;
        Markdown::try_from(markdown.clone()).map_err(|reason| invalid("markdown", &reason))?;

        let arguments = [("name", name), ("folder", folder), ("markdown", markdown)];
        Ok(arguments.map(|(field, text)| (field.to_owned(), text.into())).into_iter().collect())
    }
}

fn invalid(field: &str, reason: &str) -> Refusal {
    Refusal::refused(format!("{field}: {reason}"))
}
