use garde::Validate;
use reqwest::header::HeaderValue;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::Value;
use tanuki_plugin::protocol::PluginConnection;
use tanuki_plugin::{Result, parse};

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct Key(HeaderValue);

impl Key {
    pub fn header(&self) -> HeaderValue {
        self.0.clone()
    }
}

impl TryFrom<SecretString> for Key {
    type Error = &'static str;

    fn try_from(key: SecretString) -> std::result::Result<Self, Self::Error> {
        let key = key.expose_secret();
        let printable = key.bytes().all(|byte| byte.is_ascii_graphic());

        if !key.starts_with("ck_") || !printable {
            return Err("must be a Composio consumer key, which starts with ck_");
        }

        let mut header = HeaderValue::from_str(key).map_err(|_| "must be printable ASCII")?;
        header.set_sensitive(true);
        Ok(Self(header))
    }
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct ComposioCredential {
    pub api_key: Key,
}

impl ComposioCredential {
    pub fn read(connection: &PluginConnection) -> Result<Self> {
        parse(Value::Object(connection.credential.clone()))
    }
}
