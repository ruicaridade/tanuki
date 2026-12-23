use std::time::Duration;

use bytes::{Bytes, BytesMut};
use reqwest::header::{HeaderMap, LOCATION};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use url::Url;

use crate::errors::ImportError;

const API: &str = "https://api.github.com/repos";
const DOWNLOADS: &str = "codeload.github.com";
const TIMEOUT: Duration = Duration::from_secs(30);
const MEBIBYTE: usize = 1024 * 1024;
const RELEASE_LIMIT: usize = MEBIBYTE;
const COMMIT_LIMIT: usize = 8 * MEBIBYTE;
const ARCHIVE_LIMIT: usize = 25 * MEBIBYTE;

text!(pub Tag(1..=128) matching r"^[A-Za-z0-9_][A-Za-z0-9._+-]{0,127}$");
text!(pub Revision(40..=64) matching r"^[a-f0-9]{40}([a-f0-9]{24})?$");

#[derive(Deserialize)]
struct Release {
    tag_name: Tag,
}

#[derive(Deserialize)]
struct Commit {
    sha: Revision,
}

pub struct Head {
    pub revision: String,
    pub tag: Option<String>,
}

pub struct GithubSource {
    client: Client,
}

impl GithubSource {
    pub fn new() -> Result<Self> {
        let client = Client::builder().user_agent("tanuki").timeout(TIMEOUT).redirect(Policy::none());
        Ok(Self { client: client.build()? })
    }

    pub async fn head(
        &self,
        repository: &str,
        token: Option<&str>,
        releases_only: bool,
    ) -> Result<Head, ImportError> {
        let invalid = |_| ImportError::Refused("GitHub did not return a valid release or commit.");
        let mut tag = None;

        if releases_only {
            let latest = format!("{API}/{repository}/releases/latest");
            let release = self.fetch(&latest, token, RELEASE_LIMIT).await?;
            let release: Release = serde_json::from_slice(&release).map_err(invalid)?;
            tag = Some(release.tag_name.into_inner());
        }

        let newest = format!("{API}/{repository}/commits/{}", tag.as_deref().unwrap_or("HEAD"));
        let commit = self.fetch(&newest, token, COMMIT_LIMIT).await?;
        let commit: Commit = serde_json::from_slice(&commit).map_err(invalid)?;
        Ok(Head { revision: commit.sha.into_inner(), tag })
    }

    pub async fn archive(
        &self,
        repository: &str,
        revision: &str,
        token: Option<&str>,
    ) -> Result<Bytes, ImportError> {
        self.fetch(&format!("{API}/{repository}/zipball/{revision}"), token, ARCHIVE_LIMIT).await
    }

    async fn fetch(&self, url: &str, token: Option<&str>, limit: usize) -> Result<Bytes, ImportError> {
        let request = self.client.get(url);
        let request = match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        };
        let response = request.send().await.map_err(unreachable)?;

        if response.status() != StatusCode::FOUND {
            return read(response, limit).await;
        }

        let location = download_location(response.headers())
            .ok_or(ImportError::Refused("GitHub returned an unexpected download location."))?;
        read(self.client.get(location).send().await.map_err(unreachable)?, limit).await
    }
}

fn download_location(headers: &HeaderMap) -> Option<Url> {
    let location = Url::parse(headers.get(LOCATION)?.to_str().ok()?).ok()?;
    (location.scheme() == "https" && location.authority() == DOWNLOADS).then_some(location)
}

async fn read(mut response: Response, limit: usize) -> Result<Bytes, ImportError> {
    if is_busy(&response) {
        let reason = "GitHub is temporarily unavailable or rate limited. Try again later.";
        return Err(ImportError::Unavailable(reason));
    }

    if response.status() != StatusCode::OK {
        let reason = "GitHub could not read this repository. Check the name and Contents read access.";
        return Err(ImportError::Refused(reason));
    }

    let mut content = BytesMut::new();

    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        if content.len() + chunk.len() > limit {
            let reason = "The repository exceeds the download limit. Use a smaller skills repository.";
            return Err(ImportError::Refused(reason));
        }

        content.extend_from_slice(&chunk);
    }

    Ok(content.freeze())
}

fn is_busy(response: &Response) -> bool {
    let status = response.status();
    let exhausted = response.headers().get("X-RateLimit-Remaining").is_some_and(|left| left == "0");
    status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
        || (exhausted && status == StatusCode::FORBIDDEN)
}

fn unreachable(_: reqwest::Error) -> ImportError {
    ImportError::Unavailable("Could not reach GitHub. The next automatic check will retry.")
}
