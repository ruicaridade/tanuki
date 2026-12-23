mod disk;
mod files;
mod frame;
mod sandbox;
mod shell;
mod transfer;

pub use frame::{CommandOutput, quoted};
pub use sandbox::Sandbox;

use std::sync::Arc;

use async_trait::async_trait;
use aws_config::SdkConfig;
use aws_sdk_bedrockagentcore::Client;
use rig_core::tool::DynamicTool;
use rig_tools::workspace::Root;
use tanuki_protocol::WorkspaceKind;
use tokio::runtime::Handle;

use super::{Workspace, WorkspaceError, WorkspaceProvider};
use crate::files::WorkspaceFiles;
use crate::harnesses::pydantic_ai::dynamic;

use disk::SandboxDisk;
use files::SandboxFiles;
use frame::WORKING_DIRECTORY;
use shell::SandboxShell;

const OFFLINE_INTERPRETER: &str = "aws.codeinterpreter.v1";

pub struct CodeInterpreter {
    client: Client,
    identifier: String,
}

impl CodeInterpreter {
    pub fn new(configuration: &SdkConfig) -> Self {
        Self {
            client: Client::new(configuration),
            identifier: OFFLINE_INTERPRETER.to_owned(),
        }
    }

    pub fn with_identifier(self, identifier: impl Into<String>) -> Self {
        Self {
            identifier: identifier.into(),
            ..self
        }
    }

    pub fn sandbox(&self) -> Sandbox {
        Sandbox::new(self.client.clone(), self.identifier.clone())
    }
}

#[async_trait]
impl WorkspaceProvider for CodeInterpreter {
    fn kind(&self) -> WorkspaceKind {
        WorkspaceKind::CodeInterpreter
    }

    fn offline(&self) -> bool {
        self.identifier == OFFLINE_INTERPRETER
    }

    async fn open(&self, _: &str) -> Result<Arc<dyn Workspace>, WorkspaceError> {
        Ok(Arc::new(self.sandbox()))
    }
}

#[async_trait]
impl Workspace for Sandbox {
    fn files(&self) -> Arc<dyn WorkspaceFiles> {
        Arc::new(SandboxFiles(self.clone()))
    }

    fn root(&self) -> Root {
        Root {
            workspace: Arc::new(SandboxDisk::new(self.clone(), Handle::current())),
            base: Some(WORKING_DIRECTORY.into()),
            confine: false,
        }
    }

    fn shell(&self) -> DynamicTool {
        dynamic(SandboxShell(self.clone()))
    }

    async fn close(&self) {
        self.stop().await;
    }
}
