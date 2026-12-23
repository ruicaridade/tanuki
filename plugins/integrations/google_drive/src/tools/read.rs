use tanuki::prelude::*;

use crate::drive::{Drive, edit_word};
use crate::schema::{
    GoogleDriveCommentPage, GoogleDriveCommentsRead, GoogleDriveFileDetail, GoogleDriveFileDownload,
    GoogleDriveFileDownloadDetail, GoogleDriveFileRead, GoogleDriveSearch, GoogleDriveSearchDetail,
    GoogleSharedDriveListItem, WordEdit, WordEditDetail,
};

pub struct ReadTool {
    drive: Arc<Drive>,
}

#[tools("google_drive", external_write = false)]
impl ReadTool {
    pub fn new(drive: Arc<Drive>) -> Self {
        Self { drive }
    }

    #[tool(
        "Edit a workspace DOCX into a new local copy. Specify exact plain text, replacement and expected \
        count (default one). Matches across styled runs, including tables and headers. Skips fields and \
        pending revisions. Use tracked=false to fill a template. Upload the result separately.",
        external_write = true,
        requires_workspace
    )]
    async fn edit_word_copy(&self, context: &ToolContext, edit: WordEdit) -> Result<WordEditDetail> {
        edit_word(edit, context.files()?, context.bot.display_name.clone()).await
    }

    #[tool("List the Google shared drives you can use.")]
    async fn list_google_shared_drives(&self) -> Result<Vec<GoogleSharedDriveListItem>> {
        self.drive.list_drives().await
    }

    #[tool(
        "Search Google Drive by words in file names and contents, name, kind, folder or shared drive. \
        Without words, returns the most recently modified files first; with a folder alone, lists it."
    )]
    async fn search_google_drive(&self, search: GoogleDriveSearch) -> Result<GoogleDriveSearchDetail> {
        self.drive.search(&search).await
    }

    #[tool(
        "Read a Google Drive file as text with every comment, reply, note and suggestion: Google Docs, \
        Sheets (every sheet, with row numbers and column letters) and Slides (with speaker notes), Word, \
        Excel and PowerPoint files, PDFs and text files, with headers, footers and footnotes. In the text, \
        <ins> and <del> mark suggested or tracked insertions and deletions, including table rows and \
        cells, <format> suggested or tracked formatting changes (its change attribute says what changes) \
        and ¶ an inserted or deleted paragraph break, with their author and date when the file records \
        them; <textbox> holds a text box's contents; Excel's tracked changes come last. \
        <comment id=\"...\"> marks the text a comment is anchored to, and a Google Doc suggestion's \
        discussion comes as a comment of kind suggestion. Comments come with the first part, \
        and when there are more, read_google_drive_comments gives the rest from next_comment_cursor. \
        Long files come in parts, so pass next_offset to go on. Notices say what Google withheld."
    )]
    async fn read_google_drive_file(&self, read: GoogleDriveFileRead) -> Result<GoogleDriveFileDetail> {
        self.drive.read(&read).await
    }

    #[tool(
        "Read a Google Drive file's comments, notes and annotations without its text, or more of them from \
        next_comment_cursor or next_cursor. Notices say what couldn't be read."
    )]
    async fn read_google_drive_comments(
        &self,
        read: GoogleDriveCommentsRead,
    ) -> Result<GoogleDriveCommentPage> {
        self.drive.read_comments(&read).await
    }

    #[tool(
        "Save a Google Drive file into your workspace, to work on it with your shell or send it to someone. \
        Google Docs, Sheets and Slides are saved as Word, Excel and PowerPoint files, or as PDF.",
        requires_workspace
    )]
    async fn download_google_drive_file(
        &self,
        context: &ToolContext,
        download: GoogleDriveFileDownload,
    ) -> Result<GoogleDriveFileDownloadDetail> {
        self.drive.download(&download, context.files()?).await
    }
}
