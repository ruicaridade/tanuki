use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::StatusCode;
use reqwest::header::CONTENT_TYPE;
use serde::Serialize;
use serde_json::json;
use tanuki_plugin::protocol::WebAnswer;
use tracing::error;

use crate::errors::Result;

const JSON: &str = "application/json";

pub fn empty(status: StatusCode) -> WebAnswer {
    WebAnswer { status: status.as_u16(), headers: Vec::new(), body_base64: String::new(), events: Vec::new() }
}

pub fn json(status: StatusCode, body: &impl Serialize) -> Result<WebAnswer> {
    Ok(WebAnswer {
        headers: vec![(CONTENT_TYPE.to_string(), JSON.to_owned())],
        body_base64: BASE64_STANDARD.encode(serde_json::to_vec(body)?),
        ..empty(status)
    })
}

pub fn answer(answered: Result<WebAnswer>) -> Result<WebAnswer> {
    let failed = match answered {
        Ok(answer) => return Ok(answer),
        Err(failed) => failed,
    };

    let Some(status) = failed.status() else {
        error!(error = %failed, "request failed");
        return json(StatusCode::INTERNAL_SERVER_ERROR, &json!({ "detail": "Internal Server Error" }));
    };

    json(status, &json!({ "detail": failed.to_string() }))
}
