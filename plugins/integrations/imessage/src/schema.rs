use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::errors::RequestError;

const HANDLE_LENGTH: std::ops::RangeInclusive<usize> = 3..=254;

static HANDLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([+][1-9][0-9]{6,14}|[^@\s]+@[^@\s]+[.][^@\s]+)$").expect("a valid pattern")
});

#[derive(Debug, Serialize)]
pub struct Problem {
    pub loc: Vec<String>,
    pub msg: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
}

#[derive(Deserialize)]
#[serde(try_from = "String")]
pub struct Handle(String);

impl Handle {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Handle {
    type Error = String;

    fn try_from(handle: String) -> Result<Self, String> {
        let handle = handle.trim().to_lowercase();
        let length = handle.chars().count();
        let (shortest, longest) = (HANDLE_LENGTH.start(), HANDLE_LENGTH.end());

        if !HANDLE_LENGTH.contains(&length) {
            return Err(format!("expected {shortest} to {longest} characters, found {length}"));
        }

        if handle.contains(|letter: char| letter.is_control() && !matches!(letter, '\t' | '\n' | '\r')) {
            return Err("control characters aren't allowed".to_owned());
        }

        if !HANDLE.is_match(&handle) {
            return Err(format!("expected a match of {}", HANDLE.as_str()));
        }

        Ok(Self(handle))
    }
}

#[derive(Serialize)]
pub struct ImessageDetail {
    pub bots: Vec<ImessageBotListItem>,
    pub accounts: Vec<ImessageAccountListItem>,
}

#[derive(Serialize)]
pub struct ImessageBotListItem {
    pub name: String,
    pub display_name: String,
    pub ready: bool,
    pub problem: Option<String>,
}

#[derive(Serialize)]
pub struct ImessageAccountListItem {
    pub handle: String,
    pub linked_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImessageLinkCreate {
    pub handle: Handle,
}

impl ImessageLinkCreate {
    pub fn read(body: &[u8]) -> Result<Self, RequestError> {
        let draft: serde_json::Value = serde_json::from_slice(body).map_err(RequestError::Malformed)?;

        serde_path_to_error::deserialize(draft).map_err(|error| {
            let loc = error.path().iter().map(ToString::to_string).collect();
            RequestError::Invalid(Problem { loc, msg: error.inner().to_string(), kind: "invalid" })
        })
    }
}

#[derive(Serialize)]
pub struct ImessageLinkDetail {
    pub number: String,
    pub text: String,
    pub expires_at: DateTime<Utc>,
}
