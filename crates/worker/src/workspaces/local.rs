use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use rig_agent::tool::RegisteredTool;
use rig_tools::Shell;
use rig_tools::process::Launcher;
use rig_tools::workspace::{Local, Root};
use tanuki_protocol::WorkspaceKind;
use tempfile::TempDir;
use tracing::warn;

use super::confined::{Confined, is_supported};
use super::{Workspace, WorkspaceError, WorkspaceProvider};
use crate::directory::{DirectoryError, directory, temporary};
use crate::files::{LocalFiles, WorkspaceFiles};
use crate::settings::ShellPaths;

const SHARED_VARIABLES: [&str; 4] = ["PATH", "LANG", "LC_ALL", "LC_CTYPE"];

pub struct LocalWorkspace {
    root: PathBuf,
    paths: Arc<ShellPaths>,
}

impl LocalWorkspace {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        if !is_supported() {
            warn!("this system has no Landlock, so a bot's shell can reach whatever the worker can");
        }

        Self { root: root.into(), paths: Arc::default() }
    }

    pub fn with_shell_paths(self, paths: ShellPaths) -> Self {
        Self { paths: Arc::new(paths), ..self }
    }
}

#[async_trait]
impl WorkspaceProvider for LocalWorkspace {
    fn kind(&self) -> WorkspaceKind {
        WorkspaceKind::Local
    }

    async fn open(&self, session: &str) -> Result<Arc<dyn Workspace>, WorkspaceError> {
        Ok(Arc::new(Folder {
            path: directory(&self.root, session)?,
            temporary: Arc::new(temporary().map_err(DirectoryError::from)?),
            paths: self.paths.clone(),
        }))
    }
}

struct Folder {
    path: PathBuf,
    temporary: Arc<TempDir>,
    paths: Arc<ShellPaths>,
}

#[async_trait]
impl Workspace for Folder {
    fn files(&self) -> Arc<dyn WorkspaceFiles> {
        Arc::new(LocalFiles::new(self.path.clone()))
    }

    fn root(&self) -> Root {
        Root { workspace: Arc::new(Local), base: Some(self.path.clone()), confine: true }
    }

    fn shell(&self) -> RegisteredTool {
        let private = env::vars_os()
            .map(|(name, _)| name)
            .filter(|name| !SHARED_VARIABLES.iter().any(|shared| name == shared));

        let launcher = Launcher::default()
            .in_dir(&self.path)
            .without_env(private)
            .with_env("HOME", self.temporary.path())
            .with_env("TMPDIR", self.temporary.path());
        let workspace = Confined {
            folder: self.path.clone(),
            temporary: self.temporary.clone(),
            paths: self.paths.clone(),
        };

        RegisteredTool::from_tool(Shell {
            workspace: Arc::new(workspace),
            launcher,
            confine: true,
            ..Shell::default()
        })
    }

    async fn close(&self) {}
}
