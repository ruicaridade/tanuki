use std::num::NonZeroU32;

use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use tanuki_adapter::protocol::computer_image;

use crate::isolation::Preference;

const PREFIX: &str = "TANUKI_KUBERNETES_";

#[derive(Clone, Deserialize)]
pub struct Settings {
    #[serde(default = "Settings::namespace")]
    pub namespace: String,
    pub image: String,
    #[serde(default, deserialize_with = "preference")]
    pub isolation: Preference,
    #[serde(default = "Settings::cpu")]
    pub cpu: String,
    #[serde(default = "Settings::cpu_request")]
    pub cpu_request: String,
    #[serde(default = "Settings::memory")]
    pub memory: String,
    #[serde(default = "Settings::memory_request")]
    pub memory_request: String,
    #[serde(default = "Settings::disk_gigabytes")]
    pub disk_gigabytes: NonZeroU32,
    #[serde(default)]
    pub storage_class: Option<String>,
    #[serde(default, deserialize_with = "names")]
    pub image_pull_secrets: Vec<String>,
    #[serde(default, deserialize_with = "json")]
    pub node_selector: Map<String, Value>,
    #[serde(default, deserialize_with = "json")]
    pub tolerations: Vec<Value>,
    #[serde(default, deserialize_with = "names")]
    pub blocked_addresses: Vec<String>,
    #[serde(default)]
    pub allow_open_network: bool,
}

impl Settings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        envy::prefixed(PREFIX).from_env()
    }

    pub fn image(&self, browser: bool) -> String {
        computer_image(&self.image, browser)
    }

    pub fn disk_bytes(&self) -> u64 {
        u64::from(self.disk_gigabytes.get()) << 30
    }

    fn namespace() -> String {
        "tanuki-computers".to_owned()
    }

    fn cpu() -> String {
        "2".to_owned()
    }

    fn cpu_request() -> String {
        "100m".to_owned()
    }

    fn memory() -> String {
        "2Gi".to_owned()
    }

    fn memory_request() -> String {
        "512Mi".to_owned()
    }

    fn disk_gigabytes() -> NonZeroU32 {
        const { NonZeroU32::new(10).expect("10 is not zero") }
    }
}

fn preference<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Preference, D::Error> {
    let text = String::deserialize(deserializer)?;
    let expected = "expected levels such as nitro,kata=my-class,gvisor,container";
    Preference::parse(&text).ok_or_else(|| D::Error::custom(expected))
}

fn names<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    let text = String::deserialize(deserializer)?;
    let names = text.split(',').map(str::trim).filter(|name| !name.is_empty());
    Ok(names.map(ToOwned::to_owned).collect())
}

fn json<'de, D: Deserializer<'de>, Shape: DeserializeOwned>(deserializer: D) -> Result<Shape, D::Error> {
    serde_json::from_str(&String::deserialize(deserializer)?).map_err(D::Error::custom)
}
