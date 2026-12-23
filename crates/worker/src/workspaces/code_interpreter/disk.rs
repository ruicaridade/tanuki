use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

use base64::prelude::{BASE64_STANDARD, Engine};
use ignore::overrides::{Override, OverrideBuilder};
use rig_tools::process::{Launcher, Process, Spawn};
use rig_tools::workspace::{Contents, Listed, Listing, Observation, Stat, Workspace};
use tokio::runtime::Handle;

use super::frame::quoted;
use super::sandbox::Sandbox;
use super::transfer::first_line;
use crate::files::FileError;

const FILES_PER_CALL: usize = 100;

pub struct SandboxDisk {
    sandbox: Sandbox,
    runtime: Handle,
}

impl SandboxDisk {
    pub fn new(sandbox: Sandbox, runtime: Handle) -> Self {
        Self { sandbox, runtime }
    }

    fn script(&self, script: &str) -> io::Result<Vec<u8>> {
        self.runtime
            .block_on(self.sandbox.script(script))
            .map_err(io::Error::from)
    }

    fn read_batch(&self, paths: &[PathBuf], limit: u64) -> io::Result<Vec<Observation<Vec<u8>>>> {
        let names: Vec<String> = paths.iter().map(|path| shell_path(path)).collect();
        let output = self.script(&format!(
            "for p in {}; do if [ ! -e \"$p\" ]; then echo missing; \
             elif [ -f \"$p\" ] && [ -r \"$p\" ] && [ \"$(wc -c < \"$p\")\" -le {limit} ]; then \
             base64 -w0 -- \"$p\"; echo; else echo -; fi; done",
            names.join(" ")
        ))?;

        String::from_utf8_lossy(&output).lines().map(observed).collect()
    }
}

fn observed(line: &str) -> io::Result<Observation<Vec<u8>>> {
    match line {
        "missing" => Ok(Observation::Missing),
        "-" => Ok(Observation::Excluded),
        encoded => BASE64_STANDARD
            .decode(encoded)
            .map(Observation::Found)
            .map_err(io::Error::other),
    }
}

impl Workspace for SandboxDisk {
    fn stat(&self, path: &Path) -> io::Result<Stat> {
        let output = self.script(&format!(
            "p={}; if [ -f \"$p\" ]; then [ -w \"$p\" ] && echo writable || echo readable; \
             wc -c < \"$p\"; elif [ -d \"$p\" ]; then echo folder; \
             elif [ -e \"$p\" ]; then echo other; else echo missing; fi",
            shell_path(path)
        ))?;
        let (kind, size) = first_line(&output).ok_or_else(|| io::Error::other("no answer"))?;

        Ok(match kind {
            "folder" => Stat::Dir,
            "other" => Stat::Other,
            "missing" => Stat::Missing,
            access => Stat::File {
                size: String::from_utf8_lossy(size)
                    .trim()
                    .parse()
                    .map_err(io::Error::other)?,
                read_only: access == "readable",
                modified: None,
            },
        })
    }

    fn read(&self, path: &Path, limit: u64) -> io::Result<Contents> {
        let content = self
            .runtime
            .block_on(self.sandbox.read_file(&path.to_string_lossy(), limit))?;

        Ok(Contents {
            bytes: content.bytes,
            size: content.size,
        })
    }

    fn read_files(&self, paths: &[PathBuf], limit: u64) -> Vec<Observation<Vec<u8>>> {
        paths
            .chunks(FILES_PER_CALL)
            .flat_map(|batch| match self.read_batch(batch, limit) {
                Ok(files) => files,
                Err(error) => batch.iter().map(|_| failed(&error)).collect(),
            })
            .collect()
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        self.runtime
            .block_on(self.sandbox.write_file(&path.to_string_lossy(), bytes))
            .map_err(io::Error::from)
    }

    fn remove(&self, path: &Path) -> io::Result<()> {
        self.script(&format!("rm -- {}", shell_path(path))).map(drop)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.script(&format!("mv -f -- {} {}", shell_path(from), shell_path(to)))
            .map(drop)
    }

    fn canonical(&self, path: &Path) -> PathBuf {
        path.components().fold(PathBuf::new(), |mut folded, component| {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    folded.pop();
                }
                other => folded.push(other),
            }
            folded
        })
    }

    fn files(&self, root: &Path, glob: Option<&str>, listing: Listing) -> io::Result<Listed> {
        let globs = glob.map(|glob| globs(root, glob)).transpose()?;
        let output = self.script(&format!(
            "r={}; [ -f \"$r\" ] && {{ printf /; exit; }}; cd -- \"$r\" || exit; \
             if git rev-parse --is-inside-work-tree >/dev/null 2>&1; \
             then git ls-files -z -co --exclude-standard; else find . -type f -print0; fi",
            shell_path(root)
        ))?;
        if output == b"/" {
            return Ok(Listed {
                files: vec![root.to_path_buf()],
                failed: Vec::new(),
            });
        }

        let mut files: Vec<PathBuf> = String::from_utf8_lossy(&output)
            .split('\0')
            .map(|name| Path::new(name.trim_start_matches("./")))
            .filter(|name| !name.as_os_str().is_empty() && listing.keeps(name, false))
            .map(|name| root.join(name))
            .filter(|path| {
                globs
                    .as_ref()
                    .is_none_or(|globs| globs.matched(path, false).is_whitelist())
            })
            .collect();
        files.sort();

        Ok(Listed {
            files,
            failed: Vec::new(),
        })
    }

    fn spawn(
        &self,
        _: &Launcher,
        _: Option<&Path>,
        _: &OsStr,
        _: &[OsString],
        _: Spawn,
    ) -> io::Result<Process> {
        Err(ErrorKind::Unsupported.into())
    }
}

impl fmt::Debug for SandboxDisk {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SandboxDisk")
    }
}

impl From<FileError> for io::Error {
    fn from(error: FileError) -> Self {
        match error {
            FileError::Missing => ErrorKind::NotFound.into(),
            FileError::NotAFile => ErrorKind::InvalidInput.into(),
            FileError::Io(error) => error,
            error => Self::other(error),
        }
    }
}

fn shell_path(path: &Path) -> String {
    quoted(&path.to_string_lossy())
}

fn failed(error: &io::Error) -> Observation<Vec<u8>> {
    Observation::Failed(io::Error::new(error.kind(), error.to_string()))
}

fn globs(root: &Path, glob: &str) -> io::Result<Override> {
    OverrideBuilder::new(root)
        .add(glob)
        .and_then(|builder| builder.build())
        .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error))
}
