use serde::Deserialize;
use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::JsonObject;

#[derive(Clone, Debug, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub token_endpoint: Option<String>,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(transparent)]
pub struct Claims(JsonObject);

impl Claims {
    pub fn new(claims: JsonObject) -> Self {
        Self(claims)
    }

    pub fn text(&self, claim: &str) -> Option<&str> {
        self.0.get(claim)?.as_str().filter(|text| !text.trim().is_empty())
    }

    pub fn email_verified(&self) -> Option<bool> {
        match self.0.get("email_verified")? {
            Value::Null => None,
            Value::Bool(verified) => Some(*verified),
            Value::String(verified) => Some(verified.eq_ignore_ascii_case("true")),
            _ => Some(false),
        }
    }
}

#[schema]
pub struct BrowserSignIn {
    pub issuer: String,
    pub client_id: String,
    pub audience: String,
}
