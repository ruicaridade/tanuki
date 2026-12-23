pub mod code_interpreter;
pub mod local;

pub use code_interpreter::CodeInterpreter;
pub use local::LocalWorkspace;

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use rig_core::tool::DynamicTool;
use rig_tools::workspace::Root;
use rig_tools::{Edit, List, Read, Search, Seen, Write};
use tanuki_protocol::{Placement, WorkspaceKind};
use thiserror::Error;

use crate::directory::DirectoryError;
use crate::files::WorkspaceFiles;
use crate::harnesses::pydantic_ai::dynamic;

#[derive(Debug, Error)]
pub enum WorkspaceError {
    #[error(transparent)]
    Directory(#[from] DirectoryError),
    #[error("the sandbox session couldn't start: {0}")]
    Start(String),
    #[error("the sandbox call failed: {0}")]
    Call(String),
    #[error("the sandbox session is gone")]
    Gone,
    #[error("the sandbox returned no command result")]
    NoResult,
    #[error("the command ran longer than {0} seconds")]
    TimedOut(u64),
}

#[async_trait]
pub trait WorkspaceProvider: Send + Sync {
    fn kind(&self) -> WorkspaceKind;

    fn offline(&self) -> bool {
        false
    }

    fn supports(&self, placement: Placement) -> bool {
        placement.workspace == self.kind() && (!placement.offline || self.offline())
    }

    async fn open(&self, session: &str) -> Result<Arc<dyn Workspace>, WorkspaceError>;
}

#[async_trait]
pub trait Workspace: Send + Sync {
    fn files(&self) -> Arc<dyn WorkspaceFiles>;

    fn root(&self) -> Root;

    fn shell(&self) -> DynamicTool;

    async fn close(&self);
}

pub fn workspace_tools(workspace: &dyn Workspace, builtin: &BTreeSet<String>) -> Vec<DynamicTool> {
    let (root, seen) = (workspace.root(), Seen::default());
    let mut tools = Vec::new();

    if builtin.contains("read") {
        tools.push(dynamic(Read {
            root: root.clone(),
            seen: seen.clone(),
        }));
        tools.push(dynamic(List { root: root.clone() }));
        tools.push(dynamic(Search { root: root.clone() }));
    }
    if builtin.contains("write") {
        tools.push(dynamic(Write {
            root: root.clone(),
            seen: seen.clone(),
        }));
    }
    if builtin.contains("edit") {
        tools.push(dynamic(Edit { root, seen }));
    }
    if builtin.contains("shell") {
        tools.push(workspace.shell());
    }

    tools
}
