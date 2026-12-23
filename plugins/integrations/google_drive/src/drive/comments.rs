use tanuki::prelude::*;

use crate::documents;
use crate::drive::{Drive, is_unreadable};
use crate::google::comments::{Author, Comment, Reply};
use crate::google::files::{DOCUMENT_TYPE, File, SPREADSHEET_TYPE};
use crate::schema::{
    CommentCursor, GoogleDriveComment, GoogleDriveCommentCreate, GoogleDriveCommentDetail,
    GoogleDriveCommentKind, GoogleDriveCommentPage, GoogleDriveCommentsRead, GoogleDriveReply,
};

const PAGE_LIMIT: usize = 200;
const EMBEDDED_CURSOR: &str = "embedded:";
const DRIVE_CURSOR: &str = "drive:";
const EMBEDDED_UNREADABLE: &str =
    "Comments and notes stored inside the file couldn't be read, so only Drive comments are listed";

type Page = (Vec<GoogleDriveComment>, Option<String>);

impl Drive {
    pub async fn read_comments(&self, read: &GoogleDriveCommentsRead) -> Result<GoogleDriveCommentPage> {
        let file = self.content(&read.file).await?;
        let cursor = read.cursor.as_ref();
        let mut embedded = Vec::new();
        let mut notices = Vec::new();

        if drive_page(cursor).is_none() && holds_comments(&file.mime_type) {
            match self.extract(&file).await {
                Ok(extract) => {
                    embedded = extract.comments;
                    notices = extract.notices;
                }
                Err(error) if is_unreadable(&error) => {
                    notices.push(format!("{EMBEDDED_UNREADABLE}: {error}"));
                }
                Err(error) => return Err(error),
            }
        }

        let (comments, next_cursor) = self.comment_page(&file, embedded, cursor).await?;
        Ok(GoogleDriveCommentPage { file: file.into(), comments, next_cursor, notices })
    }

    pub async fn add_comment(&self, comment: &GoogleDriveCommentCreate) -> Result<GoogleDriveCommentDetail> {
        let file = self.resolve(&comment.file).await?;
        let created = self.google.create_comment(&file.id, &comment.text).await?;
        Ok(GoogleDriveCommentDetail { id: created.id, file: file.into() })
    }

    pub(super) async fn comment_page(
        &self,
        file: &File,
        embedded: Vec<GoogleDriveComment>,
        cursor: Option<&CommentCursor>,
    ) -> Result<Page> {
        if let Some(page) = drive_page(cursor) {
            return self.drive_comments(file, Some(page)).await;
        }

        let offset =
            cursor.and_then(|cursor| cursor.strip_prefix(EMBEDDED_CURSOR)?.parse().ok()).unwrap_or(0);
        let mut comments: Vec<_> = embedded.into_iter().skip(offset).collect();

        if comments.len() > PAGE_LIMIT {
            comments.truncate(PAGE_LIMIT);
            return Ok((comments, Some(format!("{EMBEDDED_CURSOR}{}", offset + PAGE_LIMIT))));
        }

        let (listed, next) = self.drive_comments(file, None).await?;
        comments.extend(listed);
        Ok((comments, next))
    }

    async fn drive_comments(&self, file: &File, page: Option<&str>) -> Result<Page> {
        let listed = self.google.list_comments(&file.id, page).await?;
        let comments =
            listed.comments.into_iter().filter(|comment| !comment.deleted).map(Into::into).collect();

        Ok((comments, listed.next_page_token.map(|token| format!("{DRIVE_CURSOR}{token}"))))
    }
}

fn drive_page(cursor: Option<&CommentCursor>) -> Option<&str> {
    cursor?.strip_prefix(DRIVE_CURSOR)
}

fn holds_comments(mime_type: &str) -> bool {
    matches!(mime_type, DOCUMENT_TYPE | SPREADSHEET_TYPE) || documents::parser(mime_type).is_some()
}

impl From<Comment> for GoogleDriveComment {
    fn from(comment: Comment) -> Self {
        let text = comment.content.unwrap_or_default();

        Self {
            author: display_name(comment.author),
            created_at: comment.created_time,
            quoted: comment.quoted_file_content.and_then(|quoted| quoted.value),
            resolved: Some(comment.resolved),
            replies: comment.replies.into_iter().filter(|reply| !reply.deleted).map(Into::into).collect(),
            ..Self::new(comment.id, GoogleDriveCommentKind::DriveComment, text)
        }
    }
}

impl From<Reply> for GoogleDriveReply {
    fn from(reply: Reply) -> Self {
        Self {
            author: display_name(reply.author),
            text: reply.content.unwrap_or_default(),
            created_at: reply.created_time,
            action: reply.action,
        }
    }
}

fn display_name(author: Option<Author>) -> Option<String> {
    author?.display_name
}
