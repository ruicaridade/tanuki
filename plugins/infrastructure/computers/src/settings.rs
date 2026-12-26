use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::time::Duration;

use garde::Validate;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use tanuki::Result;
use tanuki::protocol::{BROWSER_IDLE_SECONDS, computer_image};
use tanuki::settings::{from_env, json, names};

use crate::isolation::Preference;

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct ComputersSettings {
    #[serde(default = "ComputersSettings::namespace")]
    pub namespace: String,
    pub image: String,
    #[serde(default = "ComputersSettings::browser")]
    pub browser: bool,
    #[serde(default = "ComputersSettings::browser_idle_seconds")]
    #[garde(range(min = 10))]
    pub browser_idle_seconds: u32,
    #[serde(default, deserialize_with = "preference")]
    pub isolation: Preference,
    #[serde(default = "ComputersSettings::awake_limit")]
    pub awake_limit: NonZeroU32,
    #[serde(default = "ComputersSettings::idle_seconds")]
    #[garde(range(min = 60))]
    pub idle_seconds: u32,
    #[serde(default = "ComputersSettings::background_seconds")]
    pub background_seconds: u32,
    #[serde(default = "ComputersSettings::start_seconds")]
    #[garde(range(min = 10))]
    pub start_seconds: u32,
    #[serde(default = "ComputersSettings::cpu")]
    pub cpu: String,
    #[serde(default = "ComputersSettings::cpu_request")]
    pub cpu_request: String,
    #[serde(default = "ComputersSettings::memory")]
    pub memory: String,
    #[serde(default = "ComputersSettings::memory_request")]
    pub memory_request: String,
    #[serde(default = "ComputersSettings::disk_gigabytes")]
    pub disk_gigabytes: NonZeroU32,
    #[serde(default)]
    pub storage_class: Option<String>,
    #[serde(default, deserialize_with = "names")]
    pub image_pull_secrets: Vec<String>,
    #[serde(default, deserialize_with = "json")]
    pub node_selector: Map<String, Value>,
    #[serde(default, deserialize_with = "json")]
    pub tolerations: Vec<Value>,
    #[serde(default, deserialize_with = "addresses")]
    pub blocked_addresses: Vec<SocketAddr>,
    #[serde(default)]
    pub allow_open_network: bool,
}

impl ComputersSettings {
    pub fn load() -> Result<Self> {
        from_env("TANUKI_COMPUTERS_")
    }

    pub fn chosen_image(&self) -> String {
        computer_image(&self.image, self.browser)
    }

    pub fn idle(&self) -> Duration {
        Duration::from_secs(self.idle_seconds.into())
    }

    pub fn background(&self) -> Duration {
        Duration::from_secs(self.background_seconds.into())
    }

    pub fn start(&self) -> Duration {
        Duration::from_secs(self.start_seconds.into())
    }

    pub fn disk_bytes(&self) -> u64 {
        u64::from(self.disk_gigabytes.get()) << 30
    }

    fn namespace() -> String {
        "tanuki-computers".to_owned()
    }

    fn browser() -> bool {
        true
    }

    fn browser_idle_seconds() -> u32 {
        BROWSER_IDLE_SECONDS
    }

    fn awake_limit() -> NonZeroU32 {
        const { NonZeroU32::new(4).expect("4 is not zero") }
    }

    fn idle_seconds() -> u32 {
        900
    }

    fn background_seconds() -> u32 {
        6 * 3600
    }

    fn start_seconds() -> u32 {
        240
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

fn preference<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Preference, D::Error> {
    let text = String::deserialize(deserializer)?;
    let expected = "expected levels such as nitro,kata=my-class,gvisor,container";
    Preference::parse(&text).ok_or_else(|| D::Error::custom(expected))
}

fn addresses<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Vec<SocketAddr>, D::Error> {
    names(deserializer)?.iter().map(|address| address.parse().map_err(D::Error::custom)).collect()
}
