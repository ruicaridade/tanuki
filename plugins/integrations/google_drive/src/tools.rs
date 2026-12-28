use tanuki_plugin::protocol::{PluginContext, PluginEvent, ResolvedTool};
use tanuki_plugin::{Core, Refusal, Result, Tool, ToolAnswer, ToolCall, tool};
use uuid::Uuid;

use crate::drive::{Created, Drive, edit_word};
use crate::events::{
    COMMENT_ADDED, FILE_UPDATED, FILE_UPLOADED, GoogleDocCreated, GoogleDriveCommentAdded,
    GoogleDriveFileUpdated, GoogleDriveFileUploaded, comment_key, keyed, unkeyed, update_key, upload_key,
};
use crate::google::GoogleClients;
use crate::schema::{
    Assignment, GoogleDocCreate, GoogleDriveCommentCreate, GoogleDriveCommentsRead, GoogleDriveFileDownload,
    GoogleDriveFileRead, GoogleDriveFileUpdate, GoogleDriveFileUpload, GoogleDriveSearch, NoInput, WordEdit,
};

const EDIT_WORD: &str = "edit_word_copy";
const LIST_DRIVES: &str = "list_google_shared_drives";
const SEARCH: &str = "search_google_drive";
const READ_FILE: &str = "read_google_drive_file";
const READ_COMMENTS: &str = "read_google_drive_comments";
const DOWNLOAD: &str = "download_google_drive_file";
pub const LIST_WATCHES: &str = "list_google_drive_watches";
const UPLOAD: &str = "upload_google_drive_file";
const UPDATE: &str = "update_google_drive_file";
pub const CREATE_DOCUMENT: &str = "create_google_doc";
const ADD_COMMENT: &str = "add_google_drive_comment";

const READ_ONLY: &str = "this Google Drive connection is read-only";

pub const READING: [&str; 7] =
    [EDIT_WORD, LIST_DRIVES, SEARCH, READ_FILE, READ_COMMENTS, DOWNLOAD, LIST_WATCHES];

pub fn tools() -> Vec<Tool> {
    vec![
        tool::<WordEdit>(
            EDIT_WORD,
            "Edit a workspace DOCX into a new local copy. Specify exact plain text, replacement and expected \
                count (default one). Matches across styled runs, including tables and headers. Skips fields and \
                pending revisions. Use tracked=false to fill a template. Upload the result separately.",
        ),
        tool::<NoInput>(LIST_DRIVES, "List the Google shared drives you can use."),
        tool::<GoogleDriveSearch>(
            SEARCH,
            "Search Google Drive by words in file names and contents, name, kind, folder or shared drive. \
                Without words, returns the most recently modified files first; with a folder alone, lists it.",
        ),
        tool::<GoogleDriveFileRead>(
            READ_FILE,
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
                Long files come in parts, so pass next_offset to go on. Notices say what Google withheld.",
        ),
        tool::<GoogleDriveCommentsRead>(
            READ_COMMENTS,
            "Read a Google Drive file's comments, notes and annotations without its text, or more of them from \
                next_comment_cursor or next_cursor. Notices say what couldn't be read.",
        ),
        tool::<GoogleDriveFileDownload>(
            DOWNLOAD,
            "Save a Google Drive file into your workspace, to work on it with your shell or send it to someone. \
                Google Docs, Sheets and Slides are saved as Word, Excel and PowerPoint files, or as PDF.",
        ),
        tool::<NoInput>(
            LIST_WATCHES,
            "Check which Drive subscriptions are active and when push subscriptions expire. \
                Polling starts after the first successful scan. STALE means recent scans have not succeeded.",
        ),
        tool::<GoogleDriveFileUpload>(
            UPLOAD,
            "Upload a file from your workspace to a Google Drive folder, optionally converting it to a Google \
                Doc, Sheet or Slides. Upload only when someone asks.",
        ),
        tool::<GoogleDriveFileUpdate>(
            UPDATE,
            "Replace a Google Drive file's contents with a file from your workspace, keeping its link, sharing \
                and comments, and adding a version to its history. Replace only when someone asks.",
        ),
        tool::<GoogleDocCreate>(
            CREATE_DOCUMENT,
            "Create a Google Doc from Markdown in a folder. Create documents only when someone asks.",
        ),
        tool::<GoogleDriveCommentCreate>(
            ADD_COMMENT,
            "Post a comment on the whole Google Drive file. It is visible to others with access and cannot \
                be anchored to a passage. Quote the relevant text or cite its location. Only post when the \
                user or saved workflow explicitly asks for comments on the file.",
        ),
    ]
}

pub async fn call(clients: &GoogleClients, call: &ToolCall) -> Result<ToolAnswer> {
    let assignment = assigned(&call.context)?;
    let (connection_id, read_only) = (assignment.connection.id, assignment.connection.settings.read_only);
    let drive = Drive::open(clients, assignment);

    match call.name.as_str() {
        EDIT_WORD => {
            let edit: WordEdit = call.read()?;
            let author = call.context.bot.display_name.clone();
            ToolAnswer::new(&edit_word(edit, &Core::of(&call.context)?, author).await?)
        }
        LIST_DRIVES => {
            call.read::<NoInput>()?;
            ToolAnswer::new(&drive.list_drives().await?)
        }
        SEARCH => ToolAnswer::new(&drive.search(&call.read::<GoogleDriveSearch>()?).await?),
        READ_FILE => ToolAnswer::new(&drive.read(&call.read::<GoogleDriveFileRead>()?).await?),
        READ_COMMENTS => {
            ToolAnswer::new(&drive.read_comments(&call.read::<GoogleDriveCommentsRead>()?).await?)
        }
        DOWNLOAD => {
            let download: GoogleDriveFileDownload = call.read()?;
            ToolAnswer::new(&drive.download(&download, &Core::of(&call.context)?).await?)
        }
        UPLOAD | UPDATE | CREATE_DOCUMENT | ADD_COMMENT if read_only => Err(Refusal::refused(READ_ONLY)),
        UPLOAD => upload(&drive, connection_id, call).await,
        UPDATE => update(&drive, connection_id, call).await,
        CREATE_DOCUMENT => create_document(&drive, connection_id, call).await,
        ADD_COMMENT => add_comment(&drive, connection_id, call).await,
        name => Err(Refusal::refused(format!("no tool is named {name:?}"))),
    }
}

pub async fn resolve(clients: &GoogleClients, call: ToolCall) -> Result<Option<ResolvedTool>> {
    if READING.contains(&call.name.as_str()) {
        return Ok(None);
    }

    let assignment = assigned(&call.context)?;

    if assignment.connection.settings.read_only {
        return Err(Refusal::refused(READ_ONLY));
    }

    let drive = Drive::open(clients, assignment);
    let (argument, target) = match call.name.as_str() {
        UPLOAD => ("folder", drive.folder(&call.read::<GoogleDriveFileUpload>()?.folder).await?),
        CREATE_DOCUMENT => ("folder", drive.folder(&call.read::<GoogleDocCreate>()?.folder).await?),
        UPDATE => ("file", drive.content(&call.read::<GoogleDriveFileUpdate>()?.file).await?),
        ADD_COMMENT => ("file", drive.resolve(&call.read::<GoogleDriveCommentCreate>()?.file).await?),
        name => return Err(Refusal::refused(format!("no tool is named {name:?}"))),
    };

    let mut arguments = call.arguments;
    arguments.insert(argument.to_owned(), target.id.into());
    Ok(Some(ResolvedTool { permission: None, arguments }))
}

pub fn assigned(context: &PluginContext) -> Result<Assignment> {
    let connection = context.connection.clone();
    let connection = connection.ok_or_else(|| Refusal::refused("this bot has no Google Drive connection"))?;
    Assignment::read(connection).map_err(Refusal::from)
}

async fn upload(drive: &Drive, connection_id: Uuid, call: &ToolCall) -> Result<ToolAnswer> {
    let upload: GoogleDriveFileUpload = call.read()?;
    let Created { file, folder } = drive.upload(&upload, &Core::of(&call.context)?).await?;
    let uploaded = GoogleDriveFileUploaded {
        bot_id: call.context.bot.id,
        connection_id,
        file: (&file).into(),
        folder,
        uploaded_by: call.context.speaker_user_id,
        source_id: source_id(&call.context),
    };

    let event = keyed(FILE_UPLOADED, upload_key(connection_id, &file.id), &uploaded)?;
    Ok(told(ToolAnswer::new(&file)?, event))
}

async fn update(drive: &Drive, connection_id: Uuid, call: &ToolCall) -> Result<ToolAnswer> {
    let update: GoogleDriveFileUpdate = call.read()?;
    let file = drive.update(&update, &Core::of(&call.context)?).await?;
    let updated = GoogleDriveFileUpdated {
        bot_id: call.context.bot.id,
        connection_id,
        file: (&file).into(),
        updated_by: call.context.speaker_user_id,
    };

    let event = match &file.version {
        Some(version) => keyed(FILE_UPDATED, update_key(connection_id, &file.id, version), &updated)?,
        None => unkeyed(FILE_UPDATED, &updated)?,
    };
    Ok(told(ToolAnswer::new(&file)?, event))
}

async fn create_document(drive: &Drive, connection_id: Uuid, call: &ToolCall) -> Result<ToolAnswer> {
    let create: GoogleDocCreate = call.read()?;
    let Created { file, folder } = drive.create_document(create).await?;
    let created = GoogleDocCreated {
        bot_id: call.context.bot.id,
        connection_id,
        source_id: source_id(&call.context),
        document: (&file).into(),
        folder,
        created_by: call.context.speaker_user_id,
    };

    Ok(told(ToolAnswer::new(&file)?, created.event()?))
}

async fn add_comment(drive: &Drive, connection_id: Uuid, call: &ToolCall) -> Result<ToolAnswer> {
    let comment: GoogleDriveCommentCreate = call.read()?;
    let created = drive.add_comment(&comment).await?;
    let added = GoogleDriveCommentAdded {
        bot_id: call.context.bot.id,
        connection_id,
        file: (&created.file).into(),
        comment_id: created.id.clone(),
        added_by: call.context.speaker_user_id,
    };

    let event = keyed(COMMENT_ADDED, comment_key(connection_id, &created.file.id, &created.id), &added)?;
    Ok(told(ToolAnswer::new(&created)?, event))
}

fn source_id(context: &PluginContext) -> Option<Uuid> {
    context.origin.as_ref().map(|origin| origin.id)
}

fn told(mut answer: ToolAnswer, event: PluginEvent) -> ToolAnswer {
    answer.events.push(event);
    answer
}
