use chrono::{DateTime, Utc};
use reqwest::header::{CONTENT_TYPE, LOCATION};
use reqwest::{Method, RequestBuilder, Url};
use serde::{Deserialize, Serialize};
use tanuki::bytes::Bytes;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Google;
use crate::google::client::TRANSFER_TIMEOUT;
use crate::schema::GoogleDriveFileListItem;

pub const GOOGLE_PREFIX: &str = "application/vnd.google-apps.";
pub const DOCUMENT_TYPE: &str = "application/vnd.google-apps.document";
pub const SPREADSHEET_TYPE: &str = "application/vnd.google-apps.spreadsheet";
pub const PRESENTATION_TYPE: &str = "application/vnd.google-apps.presentation";
pub const FOLDER_TYPE: &str = "application/vnd.google-apps.folder";
const SHORTCUT_TYPE: &str = "application/vnd.google-apps.shortcut";

const FILE_FIELDS: &str = "id,name,mimeType,version,trashed,createdTime,modifiedTime,webViewLink,driveId,\
    parents,size,shortcutDetails(targetId)";
const ALL_DRIVES: (&str, &str) = ("supportsAllDrives", "true");
const SEARCH_PAGE_LIMIT: usize = 10;
const DRIVE_PAGE_LIMIT: usize = 10;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub version: Option<String>,
    #[serde(default)]
    pub trashed: bool,
    pub created_time: Option<DateTime<Utc>>,
    pub modified_time: Option<DateTime<Utc>>,
    pub web_view_link: Option<String>,
    pub drive_id: Option<String>,
    #[serde(default)]
    pub parents: Vec<String>,
    size: Option<String>,
    shortcut_details: Option<Shortcut>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shortcut {
    target_id: String,
}

impl File {
    pub fn is_folder(&self) -> bool {
        self.mime_type == FOLDER_TYPE
    }

    pub fn folder(&self) -> Option<&str> {
        self.parents.first().map(String::as_str)
    }

    pub fn size(&self) -> Option<u64> {
        self.size.as_ref()?.parse().ok()
    }

    pub fn shortcut_target(&self) -> Option<&str> {
        let shortcut = self.shortcut_details.as_ref().filter(|_| self.mime_type == SHORTCUT_TYPE)?;
        Some(&shortcut.target_id)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilePage {
    #[serde(default)]
    pub files: Vec<File>,
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub incomplete_search: bool,
}

#[derive(Deserialize)]
pub struct SharedDrive {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedDrivePage {
    #[serde(default)]
    drives: Vec<SharedDrive>,
    next_page_token: Option<String>,
}

#[derive(Default)]
pub struct Listing<'a> {
    pub query: &'a str,
    pub drive: Option<&'a str>,
    pub order_by: Option<&'a str>,
    pub page_size: usize,
}

pub struct Found {
    pub files: Vec<File>,
    pub incomplete: bool,
}

pub struct Upload {
    pub data: Bytes,
    pub content_type: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCreate<'a> {
    pub name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<&'a str>,
    pub parents: [&'a str; 1],
}

#[derive(Serialize)]
struct Unchanged {}

impl Google {
    pub async fn get_file(&self, file_id: &str) -> Result<File, GoogleError> {
        self.fetch(self.get(self.file_url(file_id)).query(&[("fields", FILE_FIELDS), ALL_DRIVES])).await
    }

    pub async fn list_files(&self, listing: &Listing<'_>) -> Result<Found, GoogleError> {
        let mut found = Found { files: Vec::new(), incomplete: false };
        let mut next = None;

        for _ in 0..SEARCH_PAGE_LIMIT {
            let page = self.file_page(listing, next.as_deref()).await?;

            found.files.extend(page.files);
            found.incomplete |= page.incomplete_search;
            next = page.next_page_token;

            if next.is_none() || found.files.len() >= listing.page_size {
                break;
            }
        }

        found.files.truncate(listing.page_size);
        found.incomplete |= next.is_some();
        Ok(found)
    }

    pub async fn file_page(
        &self,
        listing: &Listing<'_>,
        page: Option<&str>,
    ) -> Result<FilePage, GoogleError> {
        let fields = format!("files({FILE_FIELDS}),nextPageToken,incompleteSearch");
        let corpora = if listing.drive.is_some() { "drive" } else { "allDrives" };

        let request = self
            .get(self.files_url())
            .query(&[("q", listing.query), ("fields", &fields), ("corpora", corpora), ALL_DRIVES])
            .query(&[("includeItemsFromAllDrives", true)])
            .query(&[("pageSize", listing.page_size)])
            .query(&[("driveId", listing.drive), ("orderBy", listing.order_by), ("pageToken", page)]);

        self.fetch(request).await
    }

    pub async fn list_drives(&self) -> Result<Vec<SharedDrive>, GoogleError> {
        let mut found = Vec::new();
        let mut next: Option<String> = None;

        for _ in 0..DRIVE_PAGE_LIMIT {
            let request = self
                .get(format!("{}/drive/v3/drives", self.endpoints.api))
                .query(&[("pageSize", Some("100")), ("pageToken", next.as_deref())]);
            let page: SharedDrivePage = self.fetch(request).await?;

            found.extend(page.drives);
            next = page.next_page_token;

            if next.is_none() {
                break;
            }
        }

        Ok(found)
    }

    pub async fn export(&self, file_id: &str, mime_type: &str) -> Result<Vec<u8>, GoogleError> {
        let request =
            self.get(format!("{}/export", self.file_url(file_id))).query(&[("mimeType", mime_type)]);
        Ok(self.send(request.timeout(TRANSFER_TIMEOUT)).await?.body)
    }

    pub async fn download(&self, file_id: &str) -> Result<Vec<u8>, GoogleError> {
        let request = self.get(self.file_url(file_id)).query(&[("alt", "media"), ALL_DRIVES]);
        Ok(self.send(request.timeout(TRANSFER_TIMEOUT)).await?.body)
    }

    pub async fn create_file(&self, file: &FileCreate<'_>, upload: Upload) -> Result<File, GoogleError> {
        self.upload(self.request(Method::POST, self.upload_url()).json(file), upload).await
    }

    pub async fn update_file(&self, file_id: &str, upload: Upload) -> Result<File, GoogleError> {
        let url = format!("{}/{file_id}", self.upload_url());
        self.upload(self.request(Method::PATCH, url).json(&Unchanged {}), upload).await
    }

    async fn upload(&self, start: RequestBuilder, upload: Upload) -> Result<File, GoogleError> {
        let Upload { data, content_type } = upload;
        let start = start
            .query(&[("uploadType", "resumable"), ("fields", FILE_FIELDS), ALL_DRIVES])
            .header("X-Upload-Content-Type", content_type)
            .header("X-Upload-Content-Length", data.len());

        let session = self.send(start).await?;
        let location = session.headers.get(LOCATION).and_then(|location| location.to_str().ok());
        let location = location.filter(|location| self.serves(location)).ok_or_else(|| {
            let detail = "Google Drive didn't start the upload".to_owned();
            GoogleError::Request { status: Some(session.status), detail }
        })?;

        let transfer = self.request(Method::PUT, location).header(CONTENT_TYPE, content_type).body(data);
        self.fetch(transfer.timeout(TRANSFER_TIMEOUT)).await
    }

    fn serves(&self, location: &str) -> bool {
        let origin = |url: &str| Url::parse(url).map(|url| url.origin());
        origin(location).is_ok_and(|found| origin(&self.endpoints.api).is_ok_and(|api| api == found))
    }

    fn files_url(&self) -> String {
        format!("{}/drive/v3/files", self.endpoints.api)
    }

    pub(super) fn file_url(&self, file_id: &str) -> String {
        format!("{}/{file_id}", self.files_url())
    }

    fn upload_url(&self) -> String {
        format!("{}/upload/drive/v3/files", self.endpoints.api)
    }
}

impl From<File> for GoogleDriveFileListItem {
    fn from(file: File) -> Self {
        Self {
            folder: file.folder().map(str::to_owned),
            version: file.version,
            id: file.id,
            name: file.name,
            mime_type: file.mime_type,
            modified_at: file.modified_time,
            url: file.web_view_link,
            drive: file.drive_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::{post, put};
    use axum::{Json, Router, serve};
    use chrono::TimeDelta;
    use rcgen::{KeyPair, PKCS_RSA_SHA256};
    use reqwest::header::LOCATION;
    use serde_json::json;
    use tanuki::bytes::Bytes;
    use tanuki::prelude::*;
    use tanuki::schema::parse;
    use tokio::net::TcpListener;

    use super::{FileCreate, Upload};
    use crate::errors::GoogleError;
    use crate::google::{Endpoints, GoogleClients};

    async fn upload_to(host: &str) -> (Result<String, GoogleError>, usize) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (location, received) = (format!("http://{host}:{port}/upload"), Arc::new(AtomicUsize::new(0)));
        let counter = received.clone();
        let router = Router::new()
            .route("/token", post(async || Json(json!({ "access_token": "fake", "expires_in": 7200 }))))
            .route("/upload/drive/v3/files", post(async move || [(LOCATION, location)]))
            .route(
                "/upload",
                put(async move || {
                    counter.fetch_add(1, Ordering::SeqCst);
                    Json(json!({ "id": "doc", "name": "Report", "mimeType": "text/plain" }))
                }),
            );
        tokio::spawn(async move { serve(listener, router).await.unwrap() });

        let address = format!("http://127.0.0.1:{port}");
        let endpoints =
            Endpoints { api: address.clone(), token: format!("{address}/token"), ..Endpoints::default() };
        let credential = json!({
            "client_email": "bot@example.org",
            "private_key_id": "abcd",
            "private_key": KeyPair::generate_for(&PKCS_RSA_SHA256).unwrap().serialize_pem(),
        });
        let settings = parse(json!({ "read_only": false })).unwrap();
        let google = GoogleClients::new(endpoints.http().unwrap(), &endpoints, TimeDelta::zero()).open(
            Uuid::now_v7(),
            parse(credential).unwrap(),
            &settings,
        );
        let file = FileCreate { name: "Report", mime_type: None, parents: ["inbox"] };
        let created =
            google.create_file(&file, Upload { data: "text".into(), content_type: "text/plain" }).await;

        (created.map(|file| file.id), received.load(Ordering::SeqCst))
    }

    #[tokio::test]
    async fn an_upload_continues_only_at_the_configured_address() {
        let (created, received) = upload_to("127.0.0.1").await;
        assert_eq!((created.unwrap().as_str(), received), ("doc", 1));

        let (refused, received) = upload_to("localhost").await;
        assert!(matches!(refused, Err(GoogleError::Request { .. })));
        assert_eq!(received, 0);
    }
}
