use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tokio::time::sleep;

use crate::errors::GoogleError;
use crate::events::CHANGES;
use crate::google::Google;

const FILE_PREFIX: &str = "//drive.googleapis.com/files/";
const LIFETIME: &str = "604800s";
const RENEW_BEFORE: TimeDelta = TimeDelta::days(1);
const OPERATION_CHECKS: u32 = 6;
const FIRST_CHECK: Duration = Duration::from_millis(250);

static EVENT_FILTER: LazyLock<String> = LazyLock::new(|| {
    let types = CHANGES.iter().map(|kind| format!("event_types:\"{}\"", kind.workspace));
    types.collect::<Vec<_>>().join(" OR ")
});

text!(WatchName(1..=1000) matching r"^subscriptions/[A-Za-z0-9_-]+$");
text!(OperationName(1..=1000) matching r"^[A-Za-z0-9_/-]+$");

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    name: WatchName,
    target_resource: String,
    pub event_types: Vec<String>,
    notification_endpoint: Endpoint,
    #[serde(default)]
    drive_options: DriveOptions,
    pub expire_time: DateTime<Utc>,
    pub state: String,
}

impl Watch {
    pub fn covers_children(&self) -> bool {
        self.drive_options.include_descendants
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Endpoint {
    pubsub_topic: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct DriveOptions {
    include_descendants: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WatchPage {
    #[serde(default)]
    subscriptions: Vec<Watch>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
struct Operation {
    name: OperationName,
    #[serde(default)]
    done: bool,
    error: Option<OperationError>,
}

#[derive(Deserialize)]
struct OperationError {
    message: String,
}

pub struct WatchCreate<'a> {
    pub topic: &'a str,
    pub file_id: &'a str,
    pub types: &'a [&'static str],
    pub folder: bool,
}

impl Google {
    pub async fn list_watches(&self, topic: &str) -> Result<HashMap<String, Watch>, GoogleError> {
        let mut found = HashMap::new();
        let mut next: Option<String> = None;

        loop {
            let query = [("filter", Some(EVENT_FILTER.as_str())), ("pageToken", next.as_deref())];
            let page: WatchPage = self.fetch(self.get(self.watch_url("subscriptions")).query(&query)).await?;

            for watch in page.subscriptions {
                let watched = watch.target_resource.strip_prefix(FILE_PREFIX).map(str::to_owned);

                if let Some(file_id) = watched.filter(|_| watch.notification_endpoint.pubsub_topic == topic) {
                    found.insert(file_id, watch);
                }
            }

            next = page.next_page_token;

            if next.is_none() {
                return Ok(found);
            }
        }
    }

    pub async fn create_watch(&self, watch: WatchCreate<'_>) -> Result<(), GoogleError> {
        let request = self.request(Method::POST, self.watch_url("subscriptions")).json(&json!({
            "targetResource": format!("{FILE_PREFIX}{}", watch.file_id),
            "eventTypes": watch.types,
            "notificationEndpoint": { "pubsubTopic": watch.topic },
            "driveOptions": { "includeDescendants": watch.folder },
            "ttl": LIFETIME,
        }));
        self.complete(request).await
    }

    pub async fn update_watch(&self, watch: &Watch, types: &[&'static str]) -> Result<(), GoogleError> {
        if watch.state == "SUSPENDED" {
            let url = self.watch_url(&format!("{}:reactivate", watch.name));
            self.complete(self.request(Method::POST, url)).await?;
        }

        let mut watched: Vec<&str> = watch.event_types.iter().map(String::as_str).collect();
        watched.sort_unstable();

        if watched != types {
            self.patch_watch(watch, "eventTypes", json!(types)).await?;
        }

        if watch.expire_time < utc_now() + RENEW_BEFORE {
            self.patch_watch(watch, "ttl", json!(LIFETIME)).await?;
        }

        Ok(())
    }

    pub async fn delete_watch(&self, watch: &Watch) -> Result<(), GoogleError> {
        let request = self.request(Method::DELETE, self.watch_url(&watch.name));
        self.complete(request.query(&[("allowMissing", "true")])).await
    }

    async fn patch_watch(&self, watch: &Watch, field: &str, value: Value) -> Result<(), GoogleError> {
        let request = self.request(Method::PATCH, self.watch_url(&watch.name));
        self.complete(request.query(&[("updateMask", field)]).json(&json!({ field: value }))).await
    }

    async fn complete(&self, request: RequestBuilder) -> Result<(), GoogleError> {
        let mut operation: Operation = self.fetch(request).await?;

        for attempt in 0..OPERATION_CHECKS {
            if operation.done {
                break;
            }

            sleep(FIRST_CHECK * 2_u32.pow(attempt)).await;
            operation = self.fetch(self.get(self.watch_url(&operation.name))).await?;
        }

        if let Some(error) = operation.error {
            return Err(GoogleError::request(error.message));
        }

        if !operation.done {
            return Err(GoogleError::request("Drive watch operation still pending"));
        }

        Ok(())
    }

    fn watch_url(&self, name: &str) -> String {
        format!("{}/v1/{name}", self.endpoints.workspace_events)
    }
}
