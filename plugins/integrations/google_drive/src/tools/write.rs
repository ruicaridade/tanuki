use tanuki::prelude::*;

use crate::drive::Drive;
use crate::events::{
    GoogleDocCreated, GoogleDriveCommentAdded, GoogleDriveFileUpdated, GoogleDriveFileUploaded,
};
use crate::schema::{
    GoogleDocCreate, GoogleDriveCommentCreate, GoogleDriveCommentDetail, GoogleDriveFileListItem,
    GoogleDriveFileUpdate, GoogleDriveFileUpload,
};

pub struct WriteTool {
    drive: Arc<Drive>,
    connection_id: Uuid,
}

#[tools("google_drive")]
impl WriteTool {
    pub fn new(drive: Arc<Drive>, connection_id: Uuid) -> Self {
        Self { drive, connection_id }
    }

    #[tool(
        "Upload a file from your workspace to a Google Drive folder, optionally converting it to a Google \
        Doc, Sheet or Slides. Upload only when someone asks.",
        requires_workspace
    )]
    async fn upload_google_drive_file(
        &self,
        context: &ToolContext,
        upload: GoogleDriveFileUpload,
    ) -> Result<GoogleDriveFileListItem> {
        let file = self.drive.upload(&upload, context.files()?).await?;
        let uploaded = GoogleDriveFileUploaded {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            file: (&file).into(),
            folder: upload.folder.into_inner(),
            uploaded_by: context.initiator_user_id,
            source_id: context.origin.as_ref().map(Occurrence::id),
        };
        let key = GoogleDriveFileUploaded::key(self.connection_id, &file.id);

        context.events.emit(uploaded.draft().keyed(key)).await?;
        Ok(file)
    }

    #[tool(
        "Replace a Google Drive file's contents with a file from your workspace, keeping its link, sharing \
        and comments, and adding a version to its history. Replace only when someone asks.",
        requires_workspace
    )]
    async fn update_google_drive_file(
        &self,
        context: &ToolContext,
        update: GoogleDriveFileUpdate,
    ) -> Result<GoogleDriveFileListItem> {
        let file = self.drive.update(&update, context.files()?).await?;
        let mut updated = GoogleDriveFileUpdated {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            file: (&file).into(),
            updated_by: context.initiator_user_id,
        }
        .draft();

        if let Some(version) = &file.version {
            updated = updated.keyed(GoogleDriveFileUpdated::key(self.connection_id, &file.id, version));
        }

        context.events.emit(updated).await?;
        Ok(file)
    }

    #[tool("Create a Google Doc from Markdown in a folder. Create documents only when someone asks.")]
    async fn create_google_doc(
        &self,
        context: &ToolContext,
        create: GoogleDocCreate,
    ) -> Result<GoogleDriveFileListItem> {
        let folder = create.folder.to_string();
        let document = self.drive.create_document(create).await?;
        let created = GoogleDocCreated {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            source_id: context.origin.as_ref().map(Occurrence::id),
            document: (&document).into(),
            folder,
            created_by: context.initiator_user_id,
        };
        let key = GoogleDocCreated::key(self.connection_id, &document.id);

        context.events.emit(created.draft().keyed(key)).await?;
        Ok(document)
    }

    #[tool(
        "Post a comment on the whole Google Drive file. It is visible to others with access and cannot \
        be anchored to a passage. Quote the relevant text or cite its location. Only post when the \
        user or saved workflow explicitly asks for comments on the file."
    )]
    async fn add_google_drive_comment(
        &self,
        context: &ToolContext,
        comment: GoogleDriveCommentCreate,
    ) -> Result<GoogleDriveCommentDetail> {
        let created = self.drive.add_comment(&comment).await?;
        let added = GoogleDriveCommentAdded {
            bot_id: context.bot.id,
            connection_id: self.connection_id,
            file: (&created.file).into(),
            comment_id: created.id.clone(),
            added_by: context.initiator_user_id,
        };
        let key = GoogleDriveCommentAdded::key(self.connection_id, &created.file.id, &created.id);

        context.events.emit(added.draft().keyed(key)).await?;
        Ok(created)
    }
}
