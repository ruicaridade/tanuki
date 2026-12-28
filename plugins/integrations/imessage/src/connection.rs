use std::sync::LazyLock;

use garde::Validate;
use regex::Regex;
use reqwest::header::HeaderValue;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Map, Value};
use tanuki_plugin::parse;

const KEY_PREFIX: &str = "pho_sk_";

static PROJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^pho_prj_[0-9a-z]{1,56}$").expect("a valid pattern"));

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

#[derive(Deserialize)]
#[serde(try_from = "String")]
struct ProjectId(String);

impl TryFrom<String> for ProjectId {
    type Error = &'static str;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let id = id.trim();

        if !PROJECT.is_match(id) {
            return Err("must be a Photon project's ID, which starts with pho_prj_");
        }

        Ok(Self(id.to_owned()))
    }
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
struct PhotonCredential {
    api_key: ProjectKey,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
struct PhotonSettings {
    project_id: ProjectId,
}

pub struct Project {
    pub id: String,
    pub key: ProjectKey,
}

impl Project {
    pub fn read(credential: Map<String, Value>, settings: Map<String, Value>) -> tanuki_plugin::Result<Self> {
        let PhotonCredential { api_key } = parse(credential.into())?;
        let PhotonSettings { project_id } = parse(settings.into())?;
        Ok(Self { id: project_id.0, key: api_key })
    }
}
