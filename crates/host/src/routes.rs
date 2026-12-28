use std::net::Ipv4Addr;
use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::extract::{Path, Request, State};
use axum::http::header::{AUTHORIZATION, CONNECTION, CONTENT_LENGTH, HOST, TRANSFER_ENCODING};
use axum::http::{HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures::StreamExt;
use reqwest::Client;
use reqwest::redirect::Policy;
use secrecy::{ExposeSecret, SecretString};
use subtle::ConstantTimeEq;
use tanuki_protocol::{LARGEST_PLUGIN_MESSAGE, PROGRAM_ENVIRONMENT, PluginFailure};

use crate::process::Environment;
use crate::programs::Programs;

const KEPT_HERE: [HeaderName; 6] = [
    AUTHORIZATION,
    CONNECTION,
    CONTENT_LENGTH,
    HOST,
    TRANSFER_ENCODING,
    HeaderName::from_static(PROGRAM_ENVIRONMENT),
];

struct Passage {
    programs: Arc<Programs>,
    token: SecretString,
    client: Client,
}

pub fn router(programs: Arc<Programs>, token: SecretString) -> reqwest::Result<Router> {
    let client = Client::builder().redirect(Policy::none()).no_proxy().build()?;
    let passage = Arc::new(Passage { programs, token, client });

    Ok(Router::new()
        .route("/livez", get(async || StatusCode::NO_CONTENT))
        .route("/{plugin}", get(read_state))
        .route("/{plugin}/{*path}", any(pass))
        .with_state(passage))
}

async fn read_state(
    State(passage): State<Arc<Passage>>,
    Path(plugin): Path<String>,
    headers: HeaderMap,
) -> Response {
    if !passage.admits(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let Some(environment) = read_environment(&headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    match passage.programs.state(&plugin, &environment).await {
        Some(state) => Json(state).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn pass(
    State(passage): State<Arc<Passage>>,
    Path((plugin, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    if !passage.admits(request.headers()) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let Some(environment) = read_environment(request.headers()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let open = match passage.programs.request(&plugin, environment).await {
        Ok(open) => open,
        Err(reason) => return unavailable(reason.to_string()),
    };
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, LARGEST_PLUGIN_MESSAGE).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };

    let url = format!("http://{}:{}/{path}", Ipv4Addr::LOCALHOST, open.port);
    let sent = passage.client.request(parts.method, url).headers(passed(&parts.headers)).body(body);

    match sent.send().await {
        Ok(answer) => {
            let (status, headers) = (answer.status(), passed(answer.headers()));
            let parts = answer.bytes_stream().inspect(move |_| {
                let _ = &open;
            });
            (status, headers, Body::from_stream(parts)).into_response()
        }
        Err(error) if error.is_connect() => unavailable("it stopped answering".to_owned()),
        Err(_) => StatusCode::GATEWAY_TIMEOUT.into_response(),
    }
}

impl Passage {
    fn admits(&self, headers: &HeaderMap) -> bool {
        let given = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok());
        let given = given.and_then(|value| value.strip_prefix("Bearer ")).unwrap_or_default();
        given.as_bytes().ct_eq(self.token.expose_secret().as_bytes()).into()
    }
}

fn read_environment(headers: &HeaderMap) -> Option<Environment> {
    let Some(given) = headers.get(PROGRAM_ENVIRONMENT) else {
        return Some(Environment::new());
    };
    serde_json::from_slice(&BASE64_STANDARD.decode(given).ok()?).ok()
}

fn passed(headers: &HeaderMap) -> HeaderMap {
    let mut headers = headers.clone();

    for name in KEPT_HERE {
        headers.remove(name);
    }

    headers
}

fn unavailable(message: String) -> Response {
    let failure = PluginFailure { message, permanent: false, unwritten: true };
    (StatusCode::BAD_GATEWAY, Json(failure)).into_response()
}
