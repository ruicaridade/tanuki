use chrono::{DateTime, Utc};
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Google;

const COMMENT_FIELDS: &str = "comments(id,author(displayName),content,createdTime,resolved,deleted,\
    quotedFileContent(value),replies(author(displayName),content,createdTime,action,deleted)),nextPageToken";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
pub struct Quote {
    pub value: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub author: Option<Author>,
    pub content: Option<String>,
    pub created_time: Option<DateTime<Utc>>,
    pub action: Option<String>,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Option<Author>,
    pub content: Option<String>,
    pub created_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub resolved: bool,
    #[serde(default)]
    pub deleted: bool,
    pub quoted_file_content: Option<Quote>,
    #[serde(default)]
    pub replies: Vec<Reply>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentPage {
    #[serde(default)]
    pub comments: Vec<Comment>,
    pub next_page_token: Option<String>,
}

#[derive(Deserialize)]
pub struct CommentCreated {
    pub id: String,
}

impl Google {
    pub async fn list_comments(&self, file_id: &str, page: Option<&str>) -> Result<CommentPage, GoogleError> {
        let request = self.get(self.comments_url(file_id)).query(&[
            ("fields", Some(COMMENT_FIELDS)),
            ("pageSize", Some("100")),
            ("pageToken", page),
        ]);
        self.fetch(request).await
    }

    pub async fn create_comment(&self, file_id: &str, text: &str) -> Result<CommentCreated, GoogleError> {
        let request = self
            .request(Method::POST, self.comments_url(file_id))
            .query(&[("fields", "id")])
            .json(&json!({ "content": text }));
        self.fetch(request).await
    }

    fn comments_url(&self, file_id: &str) -> String {
        format!("{}/comments", self.file_url(file_id))
    }
}
