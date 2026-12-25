use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub const COMPUTER_VERSION: u8 = 1;
pub const COMPUTER_PORT: u16 = 7436;
pub const COMPUTER_HOME: &str = "/home/bot";
pub const COMPUTER_SKILLS: &str = "/tmp/tanuki/skills";
pub const COMPUTER_TOOLS: &str = "/tmp/tanuki/tools.sock";
pub const COMPUTER_PROGRAM: &str = "tanuki-computer";
pub const JOB_HEADER: &str = "x-tanuki-job";
pub const LONGEST_WAIT_SECONDS: u32 = 20;
pub const LARGEST_READ: usize = 1024 * 1024;
pub const LARGEST_FILE: usize = 100_000_000;
pub const TOOLS_SOCKET_VARIABLE: &str = "TANUKI_TOOLS_SOCKET";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    #[default]
    Command,
    Background,
    Upkeep,
    Agent,
}

impl JobKind {
    pub const fn is_attended(self) -> bool {
        matches!(self, Self::Command | Self::Agent)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentLogin {
    Claude,
    Codex,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobStart {
    pub arguments: Vec<String>,
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub turn: Option<Uuid>,
    #[serde(default)]
    pub kind: JobKind,
    #[serde(default)]
    pub limit_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login: Option<AgentLogin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum JobState {
    Running,
    Exited { code: i32 },
    Killed { signal: i32 },
    TimedOut,
    Stopped,
    Flooded,
    DiskFull,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStatus {
    pub state: JobState,
    pub process: u32,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub errors: String,
}

impl JobStatus {
    pub fn is_running(&self) -> bool {
        self.state == JobState::Running
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStream {
    #[default]
    Output,
    Tools,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRead {
    #[serde(default)]
    pub stream: JobStream,
    pub from: u64,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub wait: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobWrite {
    #[serde(default)]
    pub stream: JobStream,
    pub at: u64,
    #[serde(default)]
    pub close: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileToolCall {
    pub turn: Uuid,
    pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobEnd {
    pub turn: Uuid,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolMessage {
    pub connection: u32,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthRead {
    #[serde(default)]
    pub measure: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRead {
    pub path: String,
    pub limit: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileWrite {
    pub path: String,
    #[serde(default)]
    pub keep: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskUse {
    pub used: u64,
    pub size: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerHealth {
    pub version: u8,
    pub ready: bool,
    pub reachable: Vec<String>,
    pub attended: u32,
    pub background: u32,
    pub upkeep: u32,
    pub idle_seconds: u64,
    pub disk: DiskUse,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum ComputerReadiness {
    Ready,
    Starting,
    Waiting,
    Refused { reason: String },
}
