use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use rig_tools::process::{Launcher, Process, Scope, Spawn};
use rig_tools::workspace::{Contents, Listed, Listing, Local, Stat, Workspace};
use tempfile::TempDir;

use crate::settings::ShellPaths;

const SYSTEM_PATHS: [&str; 40] = [
    "/bin",
    "/lib",
    "/lib32",
    "/lib64",
    "/nix/store",
    "/sbin",
    "/usr",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/fonts",
    "/etc/gai.conf",
    "/etc/gitconfig",
    "/etc/group",
    "/etc/host.conf",
    "/etc/hosts",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/localtime",
    "/etc/mime.types",
    "/etc/nsswitch.conf",
    "/etc/os-release",
    "/etc/passwd",
    "/etc/pki/ca-trust",
    "/etc/pki/tls/cert.pem",
    "/etc/pki/tls/certs",
    "/etc/pki/tls/openssl.cnf",
    "/etc/protocols",
    "/etc/python3",
    "/etc/python3.11",
    "/etc/python3.12",
    "/etc/python3.13",
    "/etc/python3.14",
    "/etc/resolv.conf",
    "/etc/services",
    "/etc/ssl/cert.pem",
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/terminfo",
    "/etc/timezone",
];
const DEVICES: [&str; 5] = ["/dev/full", "/dev/null", "/dev/random", "/dev/urandom", "/dev/zero"];

#[derive(Debug)]
pub struct Confined {
    pub folder: PathBuf,
    pub temporary: Arc<TempDir>,
    pub paths: Arc<ShellPaths>,
}

impl Confined {
    fn restrict(&self) -> io::Result<()> {
        let readable = self.paths.readable.iter().map(PathBuf::as_path);
        let own = [self.folder.as_path(), self.temporary.path()];
        let writable = self.paths.writable.iter().map(PathBuf::as_path);

        restrict(readable, own.into_iter().chain(writable)).map(|_| ())
    }
}

pub fn is_supported() -> bool {
    thread::spawn(|| restrict([], [])).join().is_ok_and(|enforced| enforced.unwrap_or(false))
}

#[cfg(target_os = "linux")]
fn restrict<'a>(
    readable: impl IntoIterator<Item = &'a Path>,
    writable: impl IntoIterator<Item = &'a Path>,
) -> io::Result<bool> {
    use landlock::{
        ABI, Access, AccessFs, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetError, RulesetStatus,
        path_beneath_rules,
    };

    let read = AccessFs::from_read(ABI::V9);
    let write = AccessFs::from_all(ABI::V9);
    let system = SYSTEM_PATHS.iter().map(Path::new).chain(readable);
    let own = DEVICES.iter().map(Path::new).chain(writable);

    let enforce = || -> Result<RulesetStatus, RulesetError> {
        let restricted = Ruleset::default()
            .handle_access(write)?
            .scope(landlock::Scope::from_all(ABI::V9))?
            .create()?
            .add_rules(path_beneath_rules(system, read))?
            .add_rules(path_beneath_rules(own, write))?
            .restrict_self()?;
        Ok(restricted.ruleset)
    };

    enforce().map(|status| status != RulesetStatus::NotEnforced).map_err(io::Error::other)
}

#[cfg(not(target_os = "linux"))]
fn restrict<'a>(
    _: impl IntoIterator<Item = &'a Path>,
    _: impl IntoIterator<Item = &'a Path>,
) -> io::Result<bool> {
    Ok(false)
}

impl Workspace for Confined {
    fn stat(&self, path: &Path) -> io::Result<Stat> {
        Local.stat(path)
    }

    fn read(&self, path: &Path, limit: u64) -> io::Result<Contents> {
        Local.read(path, limit)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        Local.write(path, bytes)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        Local.remove(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        Local.rename(from, to)
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        Local.canonical(path)
    }

    fn files(&self, root: &Path, glob: Option<&str>, listing: Listing) -> io::Result<Listed> {
        Local.files(root, glob, listing)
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
        let start = || {
            self.restrict()?;
            scope.enter(|| Local.spawn(launcher, directory, program, arguments, how))
        };

        thread::scope(|threads| threads.spawn(start).join())
            .unwrap_or_else(|_| Err(io::Error::other("the command's thread failed")))
    }
}
