use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Isolation {
    #[default]
    Any,
    Isolated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NetworkIsolation {
    #[default]
    Any,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilesystemIsolation {
    #[default]
    Any,
    Ephemeral,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields, default)]
pub struct IsolationPolicy {
    pub harness: Isolation,
    pub workspace: Isolation,
    pub network: NetworkIsolation,
    pub filesystem: FilesystemIsolation,
    #[schemars(range(min = 1))]
    pub timeout_seconds: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentKind {
    #[default]
    Local,
    #[serde(rename = "agentcore")]
    AgentCore,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    #[default]
    Local,
    CodeInterpreter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(try_from = "RawPlacement")]
pub struct Placement {
    pub environment: EnvironmentKind,
    pub workspace: WorkspaceKind,
    pub offline: bool,
}

#[derive(Default, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields, default, rename = "Placement")]
struct RawPlacement {
    environment: EnvironmentKind,
    workspace: WorkspaceKind,
    offline: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("Offline commands require Code Interpreter")]
pub struct OfflinePlacementError;

impl TryFrom<RawPlacement> for Placement {
    type Error = OfflinePlacementError;

    fn try_from(raw: RawPlacement) -> Result<Self, Self::Error> {
        if raw.offline && raw.workspace != WorkspaceKind::CodeInterpreter {
            return Err(OfflinePlacementError);
        }

        Ok(Self {
            environment: raw.environment,
            workspace: raw.workspace,
            offline: raw.offline,
        })
    }
}

impl Placement {
    pub fn satisfies(&self, policy: &IsolationPolicy) -> bool {
        let sandboxed = self.workspace == WorkspaceKind::CodeInterpreter;

        (policy.harness == Isolation::Any || self.environment == EnvironmentKind::AgentCore)
            && (policy.workspace == Isolation::Any || sandboxed)
            && (policy.network == NetworkIsolation::Any || self.offline)
            && (policy.filesystem == FilesystemIsolation::Any || sandboxed)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowCommand {
    pub command: Vec<String>,
    pub timeout: u32,
    pub offline: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkflowOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}
