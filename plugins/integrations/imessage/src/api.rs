use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki::chat::split_message;
use tanuki::failures::{WriteError, WriteOutcome};
use tanuki::prelude::*;

use crate::connection::Project;
use crate::events::Place;
use crate::wire::{Assignment, AssignmentPage, Destination, Destinations, Problem, RotatedSecret, Sent};

const SERVICE: &str = "Photon";
const VERSION: &str = "2026-07-01";
const TIMEOUT: Duration = Duration::from_secs(30);
const MESSAGE_LIMIT: usize = 8_000;
const ASSIGNMENT_PAGES: usize = 10;

pub struct PhotonApi {
    http: Client,
    address: String,
}

impl PhotonApi {
    pub fn new(address: impl Into<String>) -> Result<Self> {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build()?;
        Ok(Self { http, address: address.into() })
    }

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

        last.ok_or_else(|| WriteError::new(SERVICE, WriteOutcome::Refused, "the message is empty").into())
    }

    async fn send_part(&self, project: &Project, place: &Place, text: &str) -> Result<String> {
        let content = |format: &str| json!({ "type": "text", "format": format, "text": text });

        match self.post::<Sent>(project, place, content("markdown")).await {
            Err(error) if refused(&error) => {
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
            .request(method, format!("{}/v1/projects/{}{path}", self.address, project.id))
            .header(AUTHORIZATION, project.key.header())
            .header("photon-version", HeaderValue::from_static(VERSION))
    }
}

async fn answer<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let failed = |error: reqwest::Error| {
        WriteError::new(SERVICE, WriteOutcome::unanswered(&error), error.without_url().to_string())
    };
    let response = request.send().await.map_err(failed)?;
    let status = response.status();

    if status.is_success() {
        return Ok(response.json().await.map_err(|error| uncertain(error.without_url().to_string()))?);
    }

    let reason = match response.json::<Problem>().await {
        Ok(problem) => format!("{} ({})", problem.detail.unwrap_or(problem.title), problem.code),
        Err(_) => status.to_string(),
    };
    Err(WriteError::new(SERVICE, outcome(status), reason).into())
}

fn outcome(status: StatusCode) -> WriteOutcome {
    if status == StatusCode::CONFLICT { WriteOutcome::Refused } else { WriteOutcome::answered(status) }
}

fn uncertain(reason: String) -> WriteError {
    WriteError::new(SERVICE, WriteOutcome::Uncertain, reason)
}

pub fn refused(error: &Error) -> bool {
    matches!(error.find(), Some(WriteError::Refused { .. }))
}
