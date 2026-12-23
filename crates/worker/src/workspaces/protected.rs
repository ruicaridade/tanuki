use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rig_core::tool::ContentHash;
use rig_tools::process::{Launcher, Process, Spawn};
use rig_tools::workspace::{Contents, Excerpt, Listed, Listing, Observation, Root, Stat, Workspace};

#[derive(Debug)]
struct Protected {
    inner: Arc<dyn Workspace>,
    base: PathBuf,
}

pub fn protected(root: Root) -> Root {
    let base = root.workspace.canonical(root.base.as_deref().unwrap_or(Path::new("")));
    Root { workspace: Arc::new(Protected { inner: root.workspace.clone(), base }), ..root }
}

impl Protected {
    fn check(&self, path: &Path) -> io::Result<()> {
        let resolved = self.inner.canonical(path);
        let within = resolved.strip_prefix(&self.base).unwrap_or(&resolved);

        if within.components().any(is_protected) {
            return Err(io::Error::new(ErrorKind::PermissionDenied, "this path is read-only"));
        }

        Ok(())
    }
}

fn is_protected(component: Component<'_>) -> bool {
    let name = component.as_os_str().to_string_lossy().to_lowercase();

    matches!(name.as_str(), ".git" | ".env")
        || [".env.", "secrets"].iter().any(|start| name.starts_with(start))
        || [".pem", ".key"].iter().any(|end| name.ends_with(end))
}

impl Workspace for Protected {
    fn host(&self) -> Option<&str> {
        self.inner.host()
    }

    fn host_for(&self, path: &Path) -> Option<&str> {
        self.inner.host_for(path)
    }

    fn stat(&self, path: &Path) -> io::Result<Stat> {
        self.inner.stat(path)
    }

    fn read(&self, path: &Path, limit: u64) -> io::Result<Contents> {
        self.inner.read(path, limit)
    }

    fn read_files(&self, paths: &[PathBuf], limit: u64) -> Vec<Observation<Vec<u8>>> {
        self.inner.read_files(paths, limit)
    }

    fn excerpt(&self, path: &Path, first: usize, count: usize) -> io::Result<Excerpt> {
        self.inner.excerpt(path, first, count)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.check(path)?;
        self.inner.write(path, bytes)
    }

    fn write_if(
        &self,
        path: &Path,
        bytes: &[u8],
        held: Option<&ContentHash>,
    ) -> io::Result<Option<Contents>> {
        self.check(path)?;
        self.inner.write_if(path, bytes, held)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.check(path)?;
        self.inner.remove(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.check(from)?;
        self.check(to)?;
        self.inner.rename(from, to)
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        self.inner.canonical(path)
    }

    fn join(&self, base: &Path, path: &Path) -> PathBuf {
        self.inner.join(base, path)
    }

    fn files(&self, root: &Path, glob: Option<&str>, listing: Listing) -> io::Result<Listed> {
        self.inner.files(root, glob, listing)
    }

    fn spawn(
        &self,
        launcher: &Launcher,
        directory: Option<&Path>,
        program: &OsStr,
        arguments: &[OsString],
        how: Spawn,
    ) -> io::Result<Process> {
        self.inner.spawn(launcher, directory, program, arguments, how)
    }
}
