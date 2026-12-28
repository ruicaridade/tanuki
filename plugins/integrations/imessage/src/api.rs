use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki_plugin::WriteOutcome;

use crate::connection::Project;
use crate::errors::{ImessageError, PhotonError, Result};
use crate::events::Place;
use crate::wire::{Assignment, AssignmentPage, Destination, Destinations, Problem, RotatedSecret, Sent};

const ADDRESS: &str = "https://api.photon.codes";
const VERSION: &str = "2026-07-01";
const TIMEOUT: Duration = Duration::from_secs(30);
const MESSAGE_LIMIT: usize = 8_000;
const ASSIGNMENT_PAGES: usize = 10;
const LARGEST_ANSWER: usize = 8 * 1024 * 1024;

pub struct PhotonApi {
    http: Client,
}

impl Default for PhotonApi {
    fn default() -> Self {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build();
        Self { http: http.expect("the platform's certificates can be read") }
    }
}

impl PhotonApi {
    pub async fn list_destinations(&self, project: &Project) -> Result<Vec<Destination>> {
        let found: Destinations = self.call(project, Method::GET, "/webhooks/destinations", None).await?;
        Ok(found.destinations)
    }

    pub async fn create_destination(&self, project: &Project, url: &str) -> Result<Destination> {
        let destination = json!({
            "name": "Tanuki",
            "url": url,
            "apiVersion": VERSION,
            "enabledEvents": ["message.received"],
        });
        self.call(project, Method::POST, "/webhooks/destinations", Some(destination)).await
    }

    pub async fn rotate_secret(&self, project: &Project, destination_id: &str) -> Result<String> {
        let path = format!("/webhooks/destinations/{destination_id}/secret-rotations");
        let rotated: RotatedSecret =
            self.call(project, Method::POST, &path, Some(json!({ "overlapSeconds": 0 }))).await?;
        Ok(rotated.signing_secret.ok_or_else(|| uncertain("no signing secret came back".to_owned()))?)
    }

    pub async fn delete_destination(&self, project: &Project, destination_id: &str) -> Result {
        let path = format!("/webhooks/destinations/{destination_id}");
        self.call::<Value>(project, Method::DELETE, &path, None).await?;
        Ok(())
    }

    pub async fn find_line(&self, project: &Project, handle: &str) -> Result<Option<String>> {
        let mut token: Option<String> = None;

        for _ in 0..ASSIGNMENT_PAGES {
            let query: Vec<_> = token.iter().map(|token| ("pageToken", token.as_str())).collect();
            let path = "/platforms/imessage/assignments";
            let request = self.request(project, Method::GET, path).query(&query);
            let page: AssignmentPage = answer(request).await?;
            let mut assignments = page.assignments.into_iter();

            if let Some(found) = assignments.find(|found| found.handle.eq_ignore_ascii_case(handle)) {
                return Ok(Some(found.assigned_phone_number));
            }

            token = page.next_page_token;

            if token.is_none() {
                break;
            }
        }

        Ok(None)
    }

    pub async fn assign_line(&self, project: &Project, handle: &str) -> Result<String> {
        if let Some(line) = self.find_line(project, handle).await? {
            return Ok(line);
        }

        let person = json!({ "handle": handle });
        let assigned: Assignment =
            self.call(project, Method::POST, "/platforms/imessage/assignments", Some(person)).await?;
        Ok(assigned.assigned_phone_number)
    }

    pub async fn set_typing(&self, project: &Project, place: &Place, active: bool) -> Result {
        let content = json!({ "type": "typing", "active": active });
        self.post::<Value>(project, place, content).await?;
        Ok(())
    }

    pub async fn send(&self, project: &Project, place: &Place, text: &str) -> Result<String> {
        let mut last = None;

        for part in split_message(text, MESSAGE_LIMIT) {
            match self.send_part(project, place, part).await {
                Err(error) if last.is_some() => {
                    return Err(uncertain(format!("only part of a long message was sent: {error}")).into());
                }
                sent => last = Some(sent?),
            }
        }

        last.ok_or_else(|| PhotonError::Refused("the message is empty".to_owned()).into())
    }

    async fn send_part(&self, project: &Project, place: &Place, text: &str) -> Result<String> {
        let content = |format: &str| json!({ "type": "text", "format": format, "text": text });

        match self.post::<Sent>(project, place, content("markdown")).await {
            Err(ImessageError::Photon(PhotonError::Refused(_))) => {
                Ok(self.post::<Sent>(project, place, content("plain")).await?.id)
            }
            sent => Ok(sent?.id),
        }
    }

    async fn post<T: DeserializeOwned>(&self, project: &Project, place: &Place, content: Value) -> Result<T> {
        let message = json!({ "spaceId": place.space_id, "senderId": place.line_id, "content": content });
        self.call(project, Method::POST, "/messages", Some(message)).await
    }

    async fn call<T: DeserializeOwned>(
        &self,
        project: &Project,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<T> {
        let request = self.request(project, method, path);

        match body {
            Some(body) => answer(request.json(&body)).await,
            None => answer(request).await,
        }
    }

    fn request(&self, project: &Project, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{ADDRESS}/v1/projects/{}{path}", project.id))
            .header(AUTHORIZATION, project.key.header())
            .header("photon-version", HeaderValue::from_static(VERSION))
    }
}

async fn answer<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let sent = request.send().await;
    let response = sent.map_err(|error| {
        PhotonError::new(WriteOutcome::unanswered(&error), error.without_url().to_string())
    })?;
    let status = response.status();
    let body = read(response).await;

    if status.is_success() {
        let answer = serde_json::from_slice(&body?);
        return Ok(answer.map_err(|_| uncertain("error decoding response body".to_owned()))?);
    }

    let problem = body.ok().and_then(|body| serde_json::from_slice::<Problem>(&body).ok());
    let reason =
        problem.map(|problem| format!("{} ({})", problem.detail.unwrap_or(problem.title), problem.code));
    Err(PhotonError::new(outcome(status), reason.unwrap_or_else(|| status.to_string())).into())
}

async fn read(mut response: Response) -> Result<Vec<u8>, PhotonError> {
    let mut body = Vec::new();

    while let Some(chunk) =
        response.chunk().await.map_err(|error| uncertain(error.without_url().to_string()))?
    {
        if body.len() + chunk.len() > LARGEST_ANSWER {
            return Err(uncertain("its answer was too large".to_owned()));
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn outcome(status: StatusCode) -> WriteOutcome {
    if status == StatusCode::CONFLICT { WriteOutcome::Refused } else { WriteOutcome::answered(status) }
}

fn uncertain(reason: String) -> PhotonError {
    PhotonError::Uncertain(reason)
}

fn split_message(text: &str, limit: usize) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text.trim();

    while !rest.is_empty() {
        let mut units = 0;
        let overflow = rest.char_indices().find(|(_, character)| {
            units += character.len_utf16();
            units > limit
        });
        let cut = overflow.map_or(rest.len(), |(end, _)| {
            let head = &rest[..end];
            head.rfind('\n').or_else(|| head.rfind(' ')).filter(|cut| *cut > 0).unwrap_or(end)
        });

        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }

    parts
}
