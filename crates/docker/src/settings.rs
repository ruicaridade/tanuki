use std::net::Ipv4Addr;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;

use ipnet::Ipv4Net;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tanuki_adapter::protocol::computer_image;

use crate::isolation::Preference;

const PREFIX: &str = "TANUKI_DOCKER_";

#[derive(Clone, Deserialize)]
pub struct Settings {
    #[serde(default = "installation")]
    pub installation: String,
    pub image: String,
    pub link_image: String,
    #[serde(default = "gateway")]
    pub gateway: String,
    #[serde(default = "facts")]
    pub facts: PathBuf,
    #[serde(default = "socket")]
    pub socket: PathBuf,
    #[serde(default)]
    pub isolation: Preference,
    #[serde(default = "most_computers")]
    pub most_computers: NonZeroUsize,
    #[serde(default = "most_disks")]
    pub most_disks: NonZeroUsize,
    #[serde(default = "cpus")]
    pub cpus: f64,
    #[serde(default = "memory_megabytes")]
    pub memory_megabytes: NonZeroU32,
    #[serde(default = "processes")]
    pub processes: NonZeroU32,
    #[serde(default = "temporary_megabytes")]
    pub temporary_megabytes: NonZeroU32,
    #[serde(default = "disk_gigabytes")]
    pub disk_gigabytes: NonZeroU32,
    #[serde(default)]
    pub blocked_addresses: Vec<String>,
}

#[derive(Clone, Deserialize)]
pub struct GatewaySettings {
    #[serde(default = "facts")]
    pub facts: PathBuf,
    #[serde(default = "socket")]
    pub socket: PathBuf,
    #[serde(default)]
    pub blocked_networks: Vec<Ipv4Net>,
    #[serde(default = "resolver")]
    pub resolver: Ipv4Addr,
}

#[derive(Clone, Deserialize)]
pub struct ScoutSettings {
    #[serde(default = "facts")]
    pub facts: PathBuf,
}

impl Settings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        from_environment()
    }

    pub fn image(&self, browser: bool) -> String {
        computer_image(&self.image, browser)
    }

    pub fn disk_bytes(&self) -> u64 {
        u64::from(self.disk_gigabytes.get()) << 30
    }

    pub fn memory_bytes(&self) -> i64 {
        i64::from(self.memory_megabytes.get()) << 20
    }
}

impl GatewaySettings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        from_environment()
    }
}

impl ScoutSettings {
    pub fn from_environment() -> Result<Self, envy::Error> {
        from_environment()
    }
}

fn from_environment<Shape: DeserializeOwned>() -> Result<Shape, envy::Error> {
    let filled = std::env::vars().filter(|(_, value)| !value.trim().is_empty());
    envy::prefixed(PREFIX).from_iter(filled)
}

fn installation() -> String {
    "tanuki".to_owned()
}

fn gateway() -> String {
    "tanuki-gateway".to_owned()
}

fn facts() -> PathBuf {
    "/run/tanuki/host/facts.json".into()
}

fn socket() -> PathBuf {
    "/run/tanuki/gateway/gateway.sock".into()
}

const fn resolver() -> Ipv4Addr {
    Ipv4Addr::new(127, 0, 0, 11)
}

const fn cpus() -> f64 {
    2.0
}

const fn most_computers() -> NonZeroUsize {
    NonZeroUsize::new(4).expect("4 is not zero")
}

const fn most_disks() -> NonZeroUsize {
    NonZeroUsize::new(100).expect("100 is not zero")
}

const fn memory_megabytes() -> NonZeroU32 {
    NonZeroU32::new(1536).expect("1536 is not zero")
}

const fn processes() -> NonZeroU32 {
    NonZeroU32::new(1024).expect("1024 is not zero")
}

const fn temporary_megabytes() -> NonZeroU32 {
    NonZeroU32::new(512).expect("512 is not zero")
}

const fn disk_gigabytes() -> NonZeroU32 {
    NonZeroU32::new(10).expect("10 is not zero")
}
