use std::slice;

use base64::DecodeError;
use base64::alphabet::URL_SAFE as ALPHABET;
use base64::engine::general_purpose::PAD;
use base64::engine::{Engine, GeneralPurpose};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const URL_SAFE: GeneralPurpose = GeneralPurpose::new(&ALPHABET, PAD);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserContent {
    Text(String),
    Items(Vec<UserItem>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum UserItem {
    Text(String),
    Binary(Binary),
    Other(Value),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binary {
    pub data: String,
    pub media_type: String,
    kind: BinaryKind,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BinaryKind {
    Binary,
}

impl Binary {
    pub fn new(content: &[u8], media_type: impl Into<String>) -> Self {
        Self {
            data: URL_SAFE.encode(content),
            media_type: media_type.into(),
            kind: BinaryKind::Binary,
            rest: Map::new(),
        }
    }

    pub fn bytes(&self) -> Result<Vec<u8>, DecodeError> {
        URL_SAFE.decode(self.data.replace('+', "-").replace('/', "_"))
    }

    pub fn parse(value: &Value) -> Option<Self> {
        Self::deserialize(value).ok()
    }
}

pub fn items(content: &Value) -> &[Value] {
    match content {
        Value::Array(items) => items,
        single => slice::from_ref(single),
    }
}

pub fn plain(content: &Value) -> String {
    match content {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
