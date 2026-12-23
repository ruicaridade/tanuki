use std::time::Duration;

use reqwest::header::HeaderMap;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use secrecy::ExposeSecret;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tanuki::prelude::*;

use crate::errors::GoogleError;
use crate::google::Endpoints;
use crate::google::auth::{ServiceAccount, Tokens};

pub const TRANSFER_TIMEOUT: Duration = Duration::from_mins(5);
pub const ANSWER_LIMIT: usize = 50_000_000;
const DETAIL_LIMIT: usize = 500;

#[derive(Clone)]
pub struct GoogleClient {
    pub(super) http: Client,
    pub(super) endpoints: Arc<Endpoints>,
    pub(super) tokens: Arc<Tokens>,
    pub(super) account: Arc<ServiceAccount>,
}

pub struct Answer {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn read<T: DeserializeOwned>(&self) -> Result<T, GoogleError> {
        serde_json::from_slice(&self.body).map_err(|error| GoogleError::unexpected(self.status, error))
    }
}

impl GoogleClient {
    pub(super) fn request(&self, method: Method, url: impl AsRef<str>) -> RequestBuilder {
        self.http.request(method, url.as_ref())
    }

    pub(super) fn get(&self, url: impl AsRef<str>) -> RequestBuilder {
        self.request(Method::GET, url)
    }

    pub(super) async fn fetch<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T, GoogleError> {
        self.send(request).await?.read()
    }

    pub(super) async fn send(&self, request: RequestBuilder) -> Result<Answer, GoogleError> {
        let token = self.tokens.get(&self.http, &self.account).await?;
        let sent = request.bearer_auth(token.expose_secret()).send().await;

        let mut response = sent.map_err(GoogleError::unanswered)?;
        let status = response.status();
        let headers = std::mem::take(response.headers_mut());
        let body = read(response).await?;

        if !status.is_success() {
            return Err(GoogleError::answered(status, refusal(status, &body)));
        }

        Ok(Answer { status, headers, body })
    }
}

async fn read(mut response: Response) -> Result<Vec<u8>, GoogleError> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(GoogleError::unanswered)? {
        if body.len() + chunk.len() > ANSWER_LIMIT {
            return Err(GoogleError::request("Google Drive sent more than 50 MB"));
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

#[derive(Deserialize)]
struct Refusal {
    error: Reason,
}

#[derive(Deserialize)]
struct Reason {
    message: String,
}

fn refusal(status: StatusCode, body: &[u8]) -> String {
    match serde_json::from_slice::<Refusal>(body) {
        Ok(refusal) => refusal.error.message.chars().take(DETAIL_LIMIT).collect(),
        Err(_) => status.canonical_reason().unwrap_or("request failed").to_owned(),
    }
}
