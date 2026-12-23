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

    pub fn denies_email(&self) -> bool {
        match self.0.get("email_verified") {
            None | Some(Value::Null | Value::Bool(true)) => false,
            Some(Value::String(verified)) => !verified.eq_ignore_ascii_case("true"),
            Some(_) => true,
        }
    }
}

#[schema]
pub struct BrowserSignIn {
    pub issuer: String,
    pub client_id: String,
    pub audience: String,
}
