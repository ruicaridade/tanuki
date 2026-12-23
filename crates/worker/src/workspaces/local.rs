use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use rig_core::tool::DynamicTool;
use rig_tools::Shell;
use rig_tools::process::Launcher;
use rig_tools::workspace::{Local, Root};
use tanuki_protocol::WorkspaceKind;

use super::{Workspace, WorkspaceError, WorkspaceProvider};
use crate::directory::directory;
use crate::files::{LocalFiles, WorkspaceFiles};
use crate::harnesses::pydantic_ai::dynamic;

pub struct LocalWorkspace {
    root: PathBuf,
}

impl LocalWorkspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

#[async_trait]
impl WorkspaceProvider for LocalWorkspace {
    fn kind(&self) -> WorkspaceKind {
        WorkspaceKind::Local
    }

    async fn open(&self, session: &str) -> Result<Arc<dyn Workspace>, WorkspaceError> {
        Ok(Arc::new(Folder(directory(&self.root, session)?)))
    }
}

struct Folder(PathBuf);

#[async_trait]
impl Workspace for Folder {
    fn files(&self) -> Arc<dyn WorkspaceFiles> {
        Arc::new(LocalFiles::new(self.0.clone()))
    }

    fn root(&self) -> Root {
        Root {
            workspace: Arc::new(Local),
            base: Some(self.0.clone()),
            confine: true,
        }
    }

    fn shell(&self) -> DynamicTool {
        let secrets = env::vars_os()
            .map(|(name, _)| name)
            .filter(|name| name.to_string_lossy().starts_with("TANUKI_"));

        dynamic(Shell {
            launcher: Launcher::default().in_dir(&self.0).without_env(secrets),
            confine: true,
            ..Shell::default()
        })
    }

    async fn close(&self) {}
}
