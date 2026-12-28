use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tanuki_plugin::WriteOutcome;
use url::{Host, Url};

use crate::answers::{
    Account, AppConnections, CallAnswer, Connections, Envelope, Execution, Executions, MetaTools, RpcAnswer,
    Schemas, Search, ToolSchema,
};
use crate::catalog::{AppSlug, ToolSlug};
use crate::connection::{ComposioCredential, Key};
use crate::errors::ComposioError;

const KEY_HEADER: &str = "x-consumer-api-key";
const PROTOCOL_HEADER: &str = "mcp-protocol-version";
const PROTOCOL_VERSION: &str = "2025-06-18";
const REQUEST_ID: u64 = 1;
const EVENT_STREAM: &str = "text/event-stream";
const ANSWER_BYTES: usize = 8 * 1024 * 1024;
const UNREADABLE: &str = "its answer had an unexpected shape";
const REASON_LIMIT: usize = 500;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const METADATA_TIMEOUT: Duration = Duration::from_secs(30);
const RUN_TIMEOUT: Duration = Duration::from_secs(90);
const NOT_ACCEPTED: [i64; 4] = [-32700, -32600, -32601, -32602];

type Answer<T> = Result<T, ComposioError>;

static CONNECTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"connected the apps: ([a-z0-9_, -]+)").expect("a valid pattern"));

#[derive(Clone, Copy, PartialEq, Eq)]
enum MetaTool {
    Search,
    Schemas,
    Connections,
    Run,
}

impl MetaTool {
    fn name(self) -> &'static str {
        match self {
            Self::Search => "COMPOSIO_SEARCH_TOOLS",
            Self::Schemas => "COMPOSIO_GET_TOOL_SCHEMAS",
            Self::Connections => "COMPOSIO_MANAGE_CONNECTIONS",
            Self::Run => "COMPOSIO_MULTI_EXECUTE_TOOL",
        }
    }

    fn timeout(self) -> Duration {
        if self == Self::Run { RUN_TIMEOUT } else { METADATA_TIMEOUT }
    }

    fn failed(self, outcome: WriteOutcome, reason: impl Into<String>) -> ComposioError {
        let reason = reason.into();

        match (self, outcome) {
            (Self::Run, WriteOutcome::Uncertain) => ComposioError::Uncertain { reason },
            (Self::Run, outcome) => ComposioError::new(outcome, format!("{reason}. Nothing was run")),
            (_, WriteOutcome::Uncertain) => ComposioError::Unavailable { reason },
            (_, outcome) => ComposioError::new(outcome, reason),
        }
    }
}

pub struct ComposioServer {
    http: Client,
    endpoint: Url,
}

impl ComposioServer {
    pub fn new(endpoint: Url) -> Answer<Self> {
        let is_loopback = match endpoint.host() {
            Some(Host::Ipv4(address)) => address.is_loopback(),
            Some(Host::Ipv6(address)) => address.is_loopback(),
            Some(Host::Domain(_)) | None => false,
        };

        if endpoint.scheme() != "https" && !is_loopback {
            return Err(ComposioError::Address);
        }

        let http = Client::builder().connect_timeout(CONNECT_TIMEOUT).redirect(Policy::none()).build();
        Ok(Self { http: http.expect("the platform's certificates can be read"), endpoint })
    }

    pub fn open(&self, credential: ComposioCredential) -> ComposioApi {
        ComposioApi { http: self.http.clone(), endpoint: self.endpoint.clone(), key: credential.api_key }
    }
}

pub struct ComposioApi {
    http: Client,
    endpoint: Url,
    key: Key,
}

pub struct RunResult {
    pub response: Value,
    pub is_partial: bool,
}

impl ComposioApi {
    pub async fn check(&self) -> Answer<()> {
        let offered = self.meta_tools().await?;
        let needed = [MetaTool::Search, MetaTool::Schemas, MetaTool::Connections, MetaTool::Run];

        for tool in needed {
            if offered.tools.iter().all(|found| found.name != tool.name()) {
                let reason = format!("it doesn't offer {}", tool.name());
                return Err(ComposioError::Refused { reason });
            }
        }

        Ok(())
    }

    pub async fn suggested_apps(&self) -> Answer<Vec<AppSlug>> {
        let offered = self.meta_tools().await?;
        let search = offered.tools.into_iter().find(|tool| tool.name == MetaTool::Search.name());
        let description = search.map(|tool| tool.description).unwrap_or_default();
        let named = CONNECTED.captures(&description).map(|found| found.extract::<1>().1[0]);
        Ok(named.unwrap_or_default().split(',').filter_map(|app| app.trim().parse().ok()).collect())
    }

    pub async fn search(&self, use_case: &str) -> Answer<Search> {
        let query = json!({ "queries": [{ "use_case": use_case }], "session": { "generate_id": true } });
        self.call(MetaTool::Search, query).await
    }

    pub async fn schema(&self, tool: &ToolSlug) -> Answer<ToolSchema> {
        let wanted = json!({ "tool_slugs": [tool], "include": ["input_schema"] });
        let Envelope { data, error, .. } = self.open(MetaTool::Schemas, wanted).await?;
        let mut found: Schemas = serde_json::from_value(data)
            .map_err(|_| MetaTool::Schemas.failed(WriteOutcome::Uncertain, shorten(error.as_ref())))?;
        let schema = found.tool_schemas.remove(&**tool).filter(|found| found.tool_slug == **tool);
        schema.ok_or_else(|| ComposioError::UnknownTool { tool: tool.clone() })
    }

    pub async fn accounts(&self, app: &AppSlug) -> Answer<Vec<Account>> {
        let accounts = self.manage(app, "list").await?.accounts;
        Ok(accounts.into_iter().filter(Account::is_active).collect())
    }

    pub async fn sign_in_link(&self, app: &AppSlug) -> Answer<Url> {
        let offered = self.manage(app, "add").await?.redirect_url;
        let link = offered.and_then(|link| Url::parse(&link).ok()).filter(is_composio);
        let reason = || format!("it gave no sign-in link for {app}");
        link.ok_or_else(|| ComposioError::Refused { reason: reason() })
    }

    pub async fn run(
        &self,
        tool: &ToolSlug,
        account: &str,
        arguments: &Map<String, Value>,
    ) -> Answer<RunResult> {
        let call = json!({
            "tools": [{ "tool_slug": tool, "account": account, "arguments": arguments }],
            "sync_response_to_workbench": false,
        });
        let Envelope { data, error, .. } = self.open(MetaTool::Run, call).await?;
        let Executions { results, remote_file_info } = serde_json::from_value(data).unwrap_or_default();
        let [Execution { tool_slug, response, error }] = <[Execution; 1]>::try_from(results)
            .map_err(|_| ComposioError::Uncertain { reason: shorten(error.as_ref()) })?;

        if tool_slug != **tool {
            let reason = "it answered about another tool".to_owned();
            return Err(ComposioError::Uncertain { reason });
        }

        let refused = response.get("successful") == Some(&Value::Bool(false));
        let error = error.filter(|error| !error.is_null());

        if error.is_some() || refused {
            let error = error.or_else(|| response.get("error").cloned());
            let reason = shorten(error.as_ref());
            return Err(ComposioError::Failed { tool: tool.clone(), reason });
        }

        Ok(RunResult { response, is_partial: remote_file_info.is_some_and(|file| !file.is_null()) })
    }

    async fn manage(&self, app: &AppSlug, action: &str) -> Answer<AppConnections> {
        let request = json!({ "toolkits": [{ "name": app, "action": action }] });
        let mut found: Connections = self.call(MetaTool::Connections, request).await?;
        Ok(found.results.remove(&**app).unwrap_or_default())
    }

    async fn meta_tools(&self) -> Answer<MetaTools> {
        self.ask(MetaTool::Search, "tools/list", json!({})).await
    }

    async fn call<T: DeserializeOwned>(&self, tool: MetaTool, arguments: Value) -> Answer<T> {
        let Envelope { successful, data, error } = self.open(tool, arguments).await?;

        if !successful {
            return Err(tool.failed(WriteOutcome::Uncertain, shorten(error.as_ref())));
        }

        serde_json::from_value(data).map_err(|_| tool.failed(WriteOutcome::Uncertain, UNREADABLE))
    }

    async fn open(&self, tool: MetaTool, arguments: Value) -> Answer<Envelope> {
        let call = json!({ "name": tool.name(), "arguments": arguments });
        let answer: CallAnswer = self.ask(tool, "tools/call", call).await?;
        let text = answer.content.first().map(|content| content.text.as_str()).unwrap_or_default();
        serde_json::from_str(text).map_err(|_| {
            let reason = if answer.is_error { shorten(Some(&text.into())) } else { UNREADABLE.to_owned() };
            tool.failed(WriteOutcome::Uncertain, reason)
        })
    }

    async fn ask<T: DeserializeOwned>(&self, tool: MetaTool, method: &str, params: Value) -> Answer<T> {
        let request = json!({ "jsonrpc": "2.0", "id": REQUEST_ID, "method": method, "params": params });
        let sent = self
            .http
            .post(self.endpoint.clone())
            .timeout(tool.timeout())
            .header(KEY_HEADER, self.key.header())
            .header(PROTOCOL_HEADER, PROTOCOL_VERSION)
            .header(ACCEPT, format!("application/json, {EVENT_STREAM}"))
            .json(&request);

        let response = sent
            .send()
            .await
            .map_err(|error| tool.failed(WriteOutcome::unanswered(&error), unanswered(&error)))?;
        let status = response.status();

        if !status.is_success() {
            return Err(tool.failed(WriteOutcome::answered(status), refusal(status)));
        }

        let answer = read_answer(tool, response).await?;

        if let Some(error) = answer.error {
            let accepted = !NOT_ACCEPTED.contains(&error.code);
            let outcome = if accepted { WriteOutcome::Uncertain } else { WriteOutcome::Refused };
            return Err(tool.failed(outcome, shorten(Some(&error.message.into()))));
        }

        let result = answer.result.unwrap_or_default();
        serde_json::from_value(result).map_err(|_| tool.failed(WriteOutcome::Uncertain, UNREADABLE))
    }
}

async fn read_answer(tool: MetaTool, mut response: Response) -> Answer<RpcAnswer> {
    let content_type = response.headers().get(CONTENT_TYPE).and_then(|value| value.to_str().ok());
    let is_stream = content_type.is_some_and(|kind| kind.starts_with(EVENT_STREAM));
    let mut body = Vec::new();

    while let Some(chunk) =
        response.chunk().await.map_err(|error| tool.failed(WriteOutcome::Uncertain, unanswered(&error)))?
    {
        if body.len() + chunk.len() > ANSWER_BYTES {
            return Err(tool.failed(WriteOutcome::Uncertain, "its answer was too large to read"));
        }

        body.extend_from_slice(&chunk);

        if is_stream
            && (body.ends_with(b"\n\n") || body.ends_with(b"\r\n\r\n"))
            && let Some(answer) = streamed(&body)
        {
            return Ok(answer);
        }
    }

    let answer = if is_stream { streamed(&body) } else { serde_json::from_slice(&body).ok() };
    answer.ok_or_else(|| tool.failed(WriteOutcome::Uncertain, UNREADABLE))
}

fn streamed(body: &[u8]) -> Option<RpcAnswer> {
    let text = String::from_utf8_lossy(body).replace("\r\n", "\n");
    let mut events = text.split("\n\n").map(|event| {
        let data = event.lines().filter_map(|line| line.strip_prefix("data:"));
        data.map(|line| line.strip_prefix(' ').unwrap_or(line)).collect::<Vec<_>>().join("\n")
    });

    events.find_map(|data| {
        let answer: RpcAnswer = serde_json::from_str(&data).ok()?;
        (answer.id == json!(REQUEST_ID)).then_some(answer)
    })
}

fn is_composio(link: &Url) -> bool {
    let is_owned = |host: &str| host == "composio.dev" || host.ends_with(".composio.dev");
    link.scheme() == "https" && link.host_str().is_some_and(is_owned)
}

fn unanswered(error: &reqwest::Error) -> &'static str {
    match error {
        error if error.is_timeout() => "it took too long to answer",
        error if error.is_connect() => "it couldn't be reached",
        _ => "the connection failed",
    }
}

fn refusal(status: StatusCode) -> String {
    match status {
        StatusCode::UNAUTHORIZED => {
            "it doesn't accept the connection's key, so an admin needs to replace it".to_owned()
        }
        StatusCode::TOO_MANY_REQUESTS => "its rate limit was hit; wait a minute".to_owned(),
        status => format!("it answered HTTP {}", status.as_u16()),
    }
}

fn shorten(error: Option<&Value>) -> String {
    let text = match error {
        Some(Value::String(text)) => text.clone(),
        Some(error) if !error.is_null() => error.to_string(),
        _ => "it gave no reason".to_owned(),
    };
    text.chars().take(REASON_LIMIT).collect()
}
