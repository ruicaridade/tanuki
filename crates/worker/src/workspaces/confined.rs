use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rig_core::tool::ContentHash;
use rig_tools::process::{Launcher, Process, Scope, Spawn};
use rig_tools::workspace::{Contents, Excerpt, Listed, Listing, Local, Observation, Stat, Workspace};
use tempfile::TempDir;

use crate::boundary::within;
use crate::settings::ShellPaths;

#[derive(Clone, Debug)]
pub struct Confined {
    pub folder: PathBuf,
    pub temporary: Arc<TempDir>,
    pub paths: Arc<ShellPaths>,
}

impl Confined {
    fn within<Value: Send>(&self, work: impl FnOnce() -> io::Result<Value> + Send) -> io::Result<Value> {
        let readable: Vec<_> = self.paths.readable.iter().map(PathBuf::as_path).collect();
        let own = [self.folder.as_path(), self.temporary.path()];
        let writable: Vec<_> =
            own.into_iter().chain(self.paths.writable.iter().map(PathBuf::as_path)).collect();

        within(&readable, &writable, work)
    }
}

impl Workspace for Confined {
    fn stat(&self, path: &Path) -> io::Result<Stat> {
        Local.stat(path)
    }

    fn read(&self, path: &Path, limit: u64) -> io::Result<Contents> {
        self.within(|| Local.read(path, limit))
    }

    fn read_files(&self, paths: &[PathBuf], limit: u64) -> Vec<Observation<Vec<u8>>> {
        self.within(|| Ok(Local.read_files(paths, limit))).unwrap_or_else(|error| {
            let failed = |_| Observation::Failed(io::Error::new(error.kind(), error.to_string()));
            paths.iter().map(failed).collect()
        })
    }

    fn excerpt(&self, path: &Path, first: usize, count: usize) -> io::Result<Excerpt> {
        self.within(|| Local.excerpt(path, first, count))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.within(|| Local.write(path, bytes))
    }

    fn write_if(
        &self,
        path: &Path,
        bytes: &[u8],
        held: Option<&ContentHash>,
    ) -> io::Result<Option<Contents>> {
        self.within(|| Local.write_if(path, bytes, held))
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.within(|| Local.remove(path))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.within(|| Local.rename(from, to))
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        Local.canonical(path)
    }

    fn files(&self, root: &Path, glob: Option<&str>, listing: Listing) -> io::Result<Listed> {
        self.within(|| Local.files(root, glob, listing))
    }

    fn spawn(
        &self,
        launcher: &Launcher,
        directory: Option<&Path>,
        program: &OsStr,
        arguments: &[OsString],
        how: Spawn,
    ) -> io::Result<Process> {
        let scope = Scope::current().unwrap_or_default();
        self.within(|| scope.enter(|| Local.spawn(launcher, directory, program, arguments, how)))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::slice;

    use super::*;

    #[test]
    fn the_file_tools_follow_no_link_out_of_the_folder() {
        let (outside, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(outside.path().join("secret.txt"), "secret").unwrap();
        symlink(outside.path(), folder.path().join("link")).unwrap();
        let confined = Confined {
            folder: folder.path().to_owned(),
            temporary: Arc::new(tempfile::tempdir().unwrap()),
            paths: Arc::default(),
        };
        let secret = folder.path().join("link/secret.txt");
        let own = folder.path().join("own.txt");

        confined.write(&own, b"own").unwrap();

        assert_eq!(confined.read(&own, 10).unwrap().bytes, b"own");
        assert!(confined.read(&secret, 10).is_err());
        assert!(confined.excerpt(&secret, 1, 1).is_err());
        assert!(matches!(confined.read_files(slice::from_ref(&secret), 10)[..], [Observation::Failed(_)]));
        assert!(confined.files(&folder.path().join("link/."), None, Listing::All).unwrap().files.is_empty());
        assert!(confined.write(&secret, b"changed").is_err());
        assert!(confined.rename(&own, &secret).is_err());
        assert!(confined.remove(&secret).is_err());
        assert_eq!(fs::read(outside.path().join("secret.txt")).unwrap(), b"secret");
    }
}
