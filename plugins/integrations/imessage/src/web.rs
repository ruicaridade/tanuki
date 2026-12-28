use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::StatusCode;
use serde::Serialize;
use serde_json::json;
use tanuki_plugin::Refusal;
use tanuki_plugin::protocol::{WebAnswer, WebRequest};
use tracing::error;

use crate::errors::{ImessageError, RequestError, Result};

pub fn body(request: &WebRequest) -> Result<Vec<u8>> {
    let body = BASE64_STANDARD.decode(&request.body_base64);
    Ok(body.map_err(|_| Refusal::refused("the request body isn't valid base64"))?)
}

pub fn empty(status: StatusCode) -> WebAnswer {
    WebAnswer { status: status.as_u16(), headers: Vec::new(), body_base64: String::new(), events: Vec::new() }
}

pub fn json(status: StatusCode, value: &impl Serialize) -> Result<WebAnswer> {
    Ok(WebAnswer {
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body_base64: BASE64_STANDARD.encode(serde_json::to_vec(value)?),
        ..empty(status)
    })
}

pub fn answered(answer: Result<WebAnswer>) -> WebAnswer {
    answer.or_else(|error| refuse(&error)).unwrap_or_else(|_| empty(StatusCode::INTERNAL_SERVER_ERROR))
}

fn refuse(refused: &ImessageError) -> Result<WebAnswer> {
    let Some(status) = refused.status() else {
        error!(error = %refused, "request failed");
        let detail = json!({ "detail": "Internal Server Error" });
        return json(StatusCode::INTERNAL_SERVER_ERROR, &detail);
    };

    match refused {
        ImessageError::Request(RequestError::Invalid(problem)) => {
            json(status, &json!({ "detail": [problem] }))
        }
        _ => json(status, &json!({ "detail": refused.to_string() })),
    }
}
