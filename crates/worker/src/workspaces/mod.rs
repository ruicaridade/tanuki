pub mod code_interpreter;
mod confined;
pub mod local;
mod protected;

pub use code_interpreter::CodeInterpreter;
pub use local::LocalWorkspace;

use std::collections::BTreeSet;
use std::sync::Arc;

use async_trait::async_trait;
use rig_agent::tool::{RegisteredTool, ToolSet};
use rig_tools::workspace::Root;
use rig_tools::{Edit, List, Read, Search, Seen, Write};
use tanuki_protocol::{Placement, WorkspaceKind};
use thiserror::Error;

use crate::directory::DirectoryError;
use crate::files::WorkspaceFiles;
use crate::workspaces::protected::protected;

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

    fn shell(&self) -> RegisteredTool;

    async fn close(&self);
}

pub fn workspace_tools(workspace: &dyn Workspace, builtin: &BTreeSet<String>) -> ToolSet {
    let (root, seen) = (protected(workspace.root()), Seen::default());
    let mut tools = ToolSet::default();

    if builtin.contains("read") {
        tools.add_tool(Read { root: root.clone(), seen: seen.clone() });
        tools.add_tool(List { root: root.clone() });
        tools.add_tool(Search { root: root.clone() });
    }
    if builtin.contains("write") {
        tools.add_tool(Write { root: root.clone(), seen: seen.clone() });
    }
    if builtin.contains("edit") {
        tools.add_tool(Edit { root, seen });
    }
    if builtin.contains("shell") {
        tools.add_registered_tool(workspace.shell());
    }

    tools
}
