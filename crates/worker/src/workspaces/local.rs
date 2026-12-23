use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use rig_agent::tool::RegisteredTool;
use rig_tools::Shell;
use rig_tools::process::Launcher;
use rig_tools::workspace::Root;
use tanuki_protocol::WorkspaceKind;

use super::confined::Confined;
use super::{Workspace, WorkspaceError, WorkspaceProvider};
use crate::boundary::warn_of_gaps;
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
        warn_of_gaps();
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
        Ok(Arc::new(Confined {
            folder: directory(&self.root, session)?,
            temporary: Arc::new(temporary().map_err(DirectoryError::from)?),
            paths: self.paths.clone(),
        }))
    }
}

#[async_trait]
impl Workspace for Confined {
    fn files(&self) -> Arc<dyn WorkspaceFiles> {
        Arc::new(LocalFiles::new(self.folder.clone()))
    }

    fn root(&self) -> Root {
        Root { workspace: Arc::new(self.clone()), base: Some(self.folder.clone()), confine: true }
    }

    fn shell(&self) -> RegisteredTool {
        let private = env::vars_os()
            .map(|(name, _)| name)
            .filter(|name| !SHARED_VARIABLES.iter().any(|shared| name == shared));

        let launcher = Launcher::default()
            .in_dir(&self.folder)
            .without_env(private)
            .with_env("HOME", self.temporary.path())
            .with_env("TMPDIR", self.temporary.path());

        RegisteredTool::from_tool(Shell {
            workspace: Arc::new(self.clone()),
            launcher,
            confine: true,
            ..Shell::default()
        })
    }

    async fn close(&self) {}
}
