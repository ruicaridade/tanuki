use std::time::Duration;

use parse_link_header::parse_with_rel;
use reqwest::header::LINK;
use reqwest::redirect::Policy;
use reqwest::{Client, Method, RequestBuilder, Response};
use secrecy::{ExposeSecret, SecretString};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::connection::{SentryConnectionSettings, SentryCredential};
use crate::errors::SentryError;
use crate::schema::{EventChoice, IssueEvents, IssueSearch};
use crate::wire::{Event, Issue, IssueUpdate, Note, Project, Refusal};

const TIMEOUT: Duration = Duration::from_secs(30);
const PROJECT_PAGES: usize = 10;
const DETAIL: usize = 500;
const LARGEST_ANSWER: usize = 32 * 1024 * 1024;

pub type Answer<T> = std::result::Result<T, SentryError>;

pub struct SentryApi {
    http: Client,
}

impl Default for SentryApi {
    fn default() -> Self {
        let http = Client::builder().timeout(TIMEOUT).redirect(Policy::none()).build();
        Self { http: http.expect("the platform's certificates can be read") }
    }
}

impl SentryApi {
    pub fn connect(
        &self,
        credential: &SentryCredential,
        settings: &SentryConnectionSettings,
    ) -> SentryClient {
        SentryClient {
            http: self.http.clone(),
            token: credential.token.clone(),
            root: format!("{}/api/0", settings.base_url.as_str().trim_end_matches('/')),
            organization: settings.organization.to_string(),
        }
    }
}

pub struct SentryClient {
    http: Client,
    token: SecretString,
    root: String,
    organization: String,
}

impl SentryClient {
    pub async fn list_projects(&self) -> Answer<Vec<Project>> {
        let mut found = Vec::new();
        let mut cursor = None;

        for _ in 0..PROJECT_PAGES {
            let request = self.get(&format!("/organizations/{}/projects/", self.organization));
            let response = send(request.query(&[("cursor", cursor)])).await?;

            cursor = next_cursor(&response);
            found.extend(read::<Vec<Project>>(response).await?);

            if cursor.is_none() {
                break;
            }
        }

        Ok(found)
    }

    pub async fn list_issues(&self, search: &IssueSearch, projects: &[String]) -> Answer<Vec<Issue>> {
        let request = self
            .get(&format!("/organizations/{}/issues/", self.organization))
            .query(&[("query", &*search.query), ("statsPeriod", &search.period)])
            .query(&[("sort", search.sort.to_string()), ("limit", search.limit.to_string())])
            .query(&projects.iter().map(|project| ("project", project)).collect::<Vec<_>>())
            .query(&[("environment", &search.environment)]);
        read(send(request).await?).await
    }

    pub async fn get_issue(&self, issue: &str) -> Answer<Issue> {
        read(send(self.get(&self.issue_path(issue))).await?).await
    }

    pub async fn get_issue_event(&self, issue_id: &str, choice: EventChoice) -> Answer<Event> {
        let path = format!("{}events/{choice}/", self.issue_path(issue_id));
        read(send(self.get(&path).query(&[("collapse", "adjacentEvents")])).await?).await
    }

    pub async fn list_issue_events(&self, issue_id: &str, request: &IssueEvents) -> Answer<Vec<Event>> {
        let events = self
            .get(&format!("{}events/", self.issue_path(issue_id)))
            .query(&[("statsPeriod", &*request.period), ("per_page", &request.limit.to_string())]);
        let mut found: Vec<Event> = read(send(events).await?).await?;

        found.truncate(request.limit);
        Ok(found)
    }

    pub async fn get_event(&self, project: &str, event_id: &str) -> Answer<Event> {
        let path = format!("/projects/{}/{project}/events/{event_id}/", self.organization);
        read(send(self.get(&path)).await?).await
    }

    pub async fn update_issue(&self, issue_id: &str, update: &IssueUpdate) -> Answer<()> {
        send(self.request(Method::PUT, &self.issue_path(issue_id)).json(update)).await?;
        Ok(())
    }

    pub async fn create_note(&self, issue_id: &str, text: &str) -> Answer<Note> {
        let path = format!("{}notes/", self.issue_path(issue_id));
        read(send(self.request(Method::POST, &path).json(&json!({ "text": text }))).await?).await
    }

    fn issue_path(&self, issue: &str) -> String {
        format!("/organizations/{}/issues/{issue}/", self.organization)
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.request(Method::GET, path)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let url = format!("{}{path}", self.root);
        self.http.request(method, url).bearer_auth(self.token.expose_secret())
    }
}

async fn send(request: RequestBuilder) -> Answer<Response> {
    let response = request.send().await.map_err(|error| SentryError::unanswered(&error))?;
    let status = response.status();

    if status.is_success() {
        return Ok(response);
    }

    let body = collect(response).await.unwrap_or_default();
    let detail = match serde_json::from_slice(&body) {
        Ok(Refusal { detail: Some(Value::String(detail)) }) => detail,
        Ok(Refusal { detail: Some(detail) }) => detail.to_string(),
        _ => status.canonical_reason().unwrap_or("request failed").to_owned(),
    };
    Err(SentryError::Answered { status: status.as_u16(), detail: detail.chars().take(DETAIL).collect() })
}

async fn read<T: DeserializeOwned>(response: Response) -> Answer<T> {
    let status = response.status().as_u16();
    let body = collect(response).await?;

    serde_json::from_slice(&body).map_err(|error| SentryError::Answered {
        status,
        detail: format!("Sentry sent an unexpected response: {error}"),
    })
}

async fn collect(mut response: Response) -> Answer<Vec<u8>> {
    let status = response.status().as_u16();
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|error| SentryError::unanswered(&error))? {
        if body.len() + chunk.len() > LARGEST_ANSWER {
            return Err(SentryError::Answered { status, detail: "its answer was too large".to_owned() });
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn next_cursor(response: &Response) -> Option<String> {
    let links = parse_with_rel(response.headers().get(LINK)?.to_str().ok()?).ok()?;
    let next = links.get("next")?;

    if next.params.get("results")? != "true" {
        return None;
    }

    next.params.get("cursor").cloned()
}
