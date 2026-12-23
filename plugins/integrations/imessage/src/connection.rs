use garde::Validate;
use reqwest::header::HeaderValue;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::secrets::Password;
use tanuki::text;

const KEY_PREFIX: &str = "pho_sk_";

text!(pub ProjectId(1..=64, trim) matching r"^pho_prj_[0-9a-z]+$");

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct ProjectKey(HeaderValue);

impl ProjectKey {
    pub fn header(&self) -> HeaderValue {
        self.0.clone()
    }
}

impl TryFrom<SecretString> for ProjectKey {
    type Error = &'static str;

    fn try_from(key: SecretString) -> Result<Self, Self::Error> {
        let key = key.expose_secret();
        let plausible = key.starts_with(KEY_PREFIX) && key.bytes().all(|byte| byte.is_ascii_graphic());
        let header = HeaderValue::from_str(&format!("Bearer {key}")).ok().filter(|_| plausible);
        let mut header = header.ok_or("must be a Photon project key, which starts with pho_sk_")?;

        header.set_sensitive(true);
        Ok(Self(header))
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct PhotonCredential {
    #[schemars(
        with = "Password",
        description = "A Photon project key that can read and write the project and its platforms"
    )]
    pub api_key: ProjectKey,
}

#[schema]
pub struct PhotonSettings {
    #[schemars(description = "The Photon project's ID, which starts with pho_prj_")]
    pub project_id: ProjectId,
}

pub struct Project {
    pub id: String,
    pub key: ProjectKey,
}

impl Project {
    pub fn new(credential: PhotonCredential, settings: PhotonSettings) -> Self {
        Self { id: settings.project_id.into_inner(), key: credential.api_key }
    }
}
