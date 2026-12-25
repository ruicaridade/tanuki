use serde_json::Value;
use tanuki_provider::ModelError;

const SIGN_IN: &str = "I'm not signed in to Codex. My owner can sign me in on my page in the dashboard.";

pub fn signed_out() -> ModelError {
    ModelError::Refused(SIGN_IN.to_owned())
}

pub fn failure(turn: &Value) -> ModelError {
    let error = &turn["error"];
    let reason = error["message"].as_str().unwrap_or("the turn failed");
    let info = &error["codexErrorInfo"];
    let (kind, status) = match info {
        Value::Object(fields) => {
            let named = fields.iter().next();
            let status = named.and_then(|(_, fields)| fields["httpStatusCode"].as_u64());
            (named.map_or("", |(kind, _)| kind), status)
        }
        kind => (kind.as_str().unwrap_or_default(), None),
    };

    match (kind, status) {
        ("unauthorized", _) | (_, Some(401)) => signed_out(),
        ("usageLimitExceeded" | "contextWindowExceeded" | "badRequest", _)
        | (_, Some(400 | 403 | 404 | 413 | 422)) => {
            ModelError::Refused(format!("Codex couldn't answer: {reason}"))
        }
        _ => ModelError::Answer(format!("Codex reported: {reason}")),
    }
}
