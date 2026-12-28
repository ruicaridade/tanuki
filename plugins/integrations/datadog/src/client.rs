use chrono::{DateTime, Utc};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki_plugin::Result;

use crate::answers::{
    Buckets, Found, Issue, Issues, Item, Log, Metrics, Monitor, Monitors, Refusal, Span, Trace,
};
use crate::connection::{DatadogCredential, DatadogSite};
use crate::errors::DatadogError;
use crate::moment::Moment;

const DETAIL_LIMIT: usize = 300;
const LARGEST_ANSWER: usize = 32 * 1024 * 1024;
const TRACE_FIELDS: &str = "error.message,error.type,error.stack,http.method,http.url,http.route,\
    http.status_code,db.statement,peer.service,version";

#[derive(Clone, Copy)]
pub struct Window {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

impl Window {
    pub fn between(start: Moment, end: Moment) -> Self {
        Self { start: start.resolve(), end: end.resolve() }
    }

    fn filter(self, query: &str) -> Value {
        json!({ "query": query, "from": self.start.to_rfc3339(), "to": self.end.to_rfc3339() })
    }
}

pub struct DatadogApi {
    http: Client,
    credential: DatadogCredential,
    site: DatadogSite,
}

impl DatadogApi {
    pub fn new(http: Client, credential: DatadogCredential, site: DatadogSite) -> Self {
        Self { http, credential, site }
    }

    pub async fn search_logs(&self, query: &str, window: Window, limit: usize) -> Result<Found<Vec<Log>>> {
        let search = json!({
            "filter": window.filter(query),
            "sort": "-timestamp",
            "page": { "limit": limit },
        });

        send("search logs", self.post("/api/v2/logs/events/search").json(&search)).await
    }

    pub async fn count_logs(
        &self,
        query: &str,
        window: Window,
        facet: &str,
        limit: usize,
    ) -> Result<Found<Buckets>> {
        let largest_first = json!({ "aggregation": "count", "order": "desc", "type": "measure" });
        let count = json!({
            "filter": window.filter(query),
            "compute": [{ "aggregation": "count", "type": "total" }],
            "group_by": [{ "facet": facet, "limit": limit, "sort": largest_first }],
        });

        send("count logs", self.post("/api/v2/logs/analytics/aggregate").json(&count)).await
    }

    pub async fn search_spans(&self, query: &str, window: Window, limit: usize) -> Result<Found<Vec<Span>>> {
        let search = json!({
            "data": {
                "type": "search_request",
                "attributes": {
                    "filter": window.filter(query),
                    "sort": "-timestamp",
                    "page": { "limit": limit },
                },
            },
        });

        send("search spans", self.post("/api/v2/spans/events/search").json(&search)).await
    }

    pub async fn get_trace(&self, trace_id: &str) -> Result<Trace> {
        let request =
            self.get(&format!("/api/v2/trace/{trace_id}")).query(&[("include_fields", TRACE_FIELDS)]);
        let found: Item<Trace> = send(&format!("read trace {trace_id}"), request).await?;

        Ok(found.data)
    }

    pub async fn query_metrics(&self, query: &str, window: Window) -> Result<Metrics> {
        let (from, to) = (window.start.timestamp(), window.end.timestamp());
        let request =
            self.get("/api/v1/query").query(&[("query", query)]).query(&[("from", from), ("to", to)]);

        send("query metrics", request).await
    }

    pub async fn search_monitors(&self, query: &str, limit: usize) -> Result<Monitors> {
        let request = self
            .get("/api/v1/monitor/search")
            .query(&[("query", query)])
            .query(&[("page", 0), ("per_page", limit)]);

        send("search monitors", request).await
    }

    pub async fn get_monitor(&self, monitor_id: u64) -> Result<Monitor> {
        let request = self.get(&format!("/api/v1/monitor/{monitor_id}")).query(&[("group_states", "all")]);

        send(&format!("read monitor {monitor_id}"), request).await
    }

    pub async fn search_issues(&self, query: &str, window: Window) -> Result<Issues> {
        let search = json!({
            "data": {
                "type": "search_request",
                "attributes": {
                    "query": query,
                    "from": window.start.timestamp_millis(),
                    "to": window.end.timestamp_millis(),
                    "persona": "ALL",
                    "order_by": "TOTAL_COUNT",
                },
            },
        });
        let request =
            self.post("/api/v2/error-tracking/issues/search").query(&[("include", "issue")]).json(&search);

        send("search Error Tracking issues", request).await
    }

    pub async fn get_issue(&self, issue_id: &str) -> Result<Issue> {
        let request = self.get(&format!("/api/v2/error-tracking/issues/{issue_id}"));
        let found: Item<Issue> = send(&format!("read Error Tracking issue {issue_id}"), request).await?;

        Ok(found.data)
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.request(Method::GET, path)
    }

    fn post(&self, path: &str) -> RequestBuilder {
        self.request(Method::POST, path)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("https://api.{}{path}", self.site))
            .header("DD-API-KEY", self.credential.api_key.header())
            .header("DD-APPLICATION-KEY", self.credential.application_key.header())
    }
}

async fn send<T: DeserializeOwned>(action: &str, request: RequestBuilder) -> Result<T> {
    let failed = |reason: String| DatadogError::Request { action: action.to_owned(), reason };
    let response = request.send().await.map_err(|error| failed(unanswered(&error).to_owned()))?;

    if !response.status().is_success() {
        return Err(failed(refusal(response).await).into());
    }

    let body = read(response).await.map_err(|reason| failed(reason.to_owned()))?;
    let answer = serde_json::from_slice(&body);
    Ok(answer.map_err(|_| failed("the response had an unexpected shape".to_owned()))?)
}

async fn read(mut response: Response) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|error| unanswered(&error))? {
        if body.len() + chunk.len() > LARGEST_ANSWER {
            return Err("its answer was too large");
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn unanswered(error: &reqwest::Error) -> &'static str {
    match error {
        error if error.is_timeout() => "it took too long to answer",
        error if error.is_connect() => "it couldn't be reached",
        _ => "the connection failed",
    }
}

async fn refusal(response: Response) -> String {
    let reason = match response.status() {
        StatusCode::UNAUTHORIZED => "the connection's API or application key was refused".to_owned(),
        StatusCode::FORBIDDEN => {
            "the connection's application key lacks the read permission this needs".to_owned()
        }
        StatusCode::NOT_FOUND => "nothing was found".to_owned(),
        StatusCode::TOO_MANY_REQUESTS => {
            "the rate limit was hit; wait a minute before trying again".to_owned()
        }
        status => format!("it answered HTTP {}", status.as_u16()),
    };
    let body = read(response).await.unwrap_or_default();
    let refusal: Refusal = serde_json::from_slice(&body).unwrap_or_default();
    let messages: Vec<&str> = refusal.errors.iter().filter_map(Value::as_str).collect();

    if messages.is_empty() {
        return reason;
    }

    let detail: String = messages.join("; ").chars().take(DETAIL_LIMIT).collect();
    format!("{reason} ({detail})")
}
