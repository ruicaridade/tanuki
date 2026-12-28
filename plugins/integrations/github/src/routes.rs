use axum::extract::Query;
use axum::http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION};
use axum::http::{HeaderName, StatusCode, Uri};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::de::DeserializeOwned;
use serde_json::json;
use tanuki_plugin::Result;
use tanuki_plugin::protocol::{WebAnswer, WebRequest};

use crate::errors::SetupError;
use crate::schema::{SetupCallback, SetupStart};
use crate::setup::SetupService;

const START: &str = "/bots/{name}/app";
const FINISH: &str = "/apps/callback";

pub async fn answer(setups: SetupService<'_>, request: &WebRequest) -> Result<WebAnswer> {
    let answered = match request.route.as_deref().unwrap_or(&request.path) {
        START => start(setups, request).await,
        FINISH => finish(setups, request).await,
        _ => return Ok(respond(StatusCode::NOT_FOUND, vec![], "")),
    };

    answered.or_else(refuse)
}

async fn start(setups: SetupService<'_>, request: &WebRequest) -> Result<WebAnswer, SetupError> {
    let admin = request.user.as_ref().filter(|user| user.admin).ok_or(SetupError::AdminRequired)?;
    let SetupStart { owner, personal } = read(&request.query)?;
    let owner = owner.or_else(|| setups.settings.owner.clone()).ok_or(SetupError::OwnerMissing)?;
    let name = request.parameters.get("name").map(String::as_str).unwrap_or_default();
    let page = setups.start(name, owner, personal, admin.id).await?;

    let policy = format!(
        "default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action {}",
        setups.settings.web()
    );
    let headers =
        vec![(CONTENT_TYPE, "text/html; charset=utf-8".to_owned()), (CONTENT_SECURITY_POLICY, policy)];
    Ok(respond(StatusCode::OK, headers, &page))
}

async fn finish(setups: SetupService<'_>, request: &WebRequest) -> Result<WebAnswer, SetupError> {
    let SetupCallback { code, state } = read(&request.query)?;
    let installation = setups.finish(&state, &code).await?;
    Ok(respond(StatusCode::SEE_OTHER, vec![(LOCATION, installation)], ""))
}

fn read<T: DeserializeOwned>(query: &str) -> Result<T, SetupError> {
    let malformed = |reason: String| SetupError::Malformed { reason };
    let address: Uri = format!("/?{query}").parse().map_err(|_| malformed("Invalid URL".to_owned()))?;
    let Query(read) = Query::try_from_uri(&address).map_err(|rejection| malformed(rejection.body_text()))?;
    Ok(read)
}

fn refuse(error: SetupError) -> Result<WebAnswer> {
    let Some(status) = error.status() else {
        return Err(error.into());
    };

    let headers = vec![(CONTENT_TYPE, "application/json".to_owned())];
    Ok(respond(status, headers, &json!({ "detail": error.to_string() }).to_string()))
}

fn respond(status: StatusCode, headers: Vec<(HeaderName, String)>, body: &str) -> WebAnswer {
    WebAnswer {
        status: status.as_u16(),
        headers: headers.into_iter().map(|(name, value)| (name.to_string(), value)).collect(),
        body_base64: STANDARD.encode(body),
        events: Vec::new(),
    }
}
