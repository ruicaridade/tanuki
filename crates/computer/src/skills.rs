use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use base64::prelude::{BASE64_STANDARD, Engine};

use crate::error::{ComputerError, Result};
use crate::files::blocking;

const SCRIPT: &[u8] = b"#!";

#[derive(Clone)]
pub struct Skills(pub PathBuf);

impl Skills {
    pub fn has(&self, digest: &str) -> Result<bool> {
        Ok(self.folder(digest)?.is_dir())
    }

    pub async fn unpack(&self, digest: &str, files: BTreeMap<String, String>) -> Result<()> {
        let folder = self.folder(digest)?;
        let root = self.0.clone();

        blocking(move || {
            if folder.is_dir() {
                return Ok(());
            }

            fs::create_dir_all(&root)?;
            let partial = tempfile::tempdir_in(&root)?;
            for (name, encoded) in &files {
                let path = nested(name).ok_or_else(|| refused(name))?;
                let content = BASE64_STANDARD.decode(encoded).map_err(|_| refused(name))?;
                let mode = if content.starts_with(SCRIPT) { 0o755 } else { 0o644 };
                create(&partial.path().join(path), &content, mode)?;
            }

            match fs::rename(partial.path(), &folder) {
                Err(_) if folder.is_dir() => Ok(()),
                outcome => Ok(outcome?),
            }
        })
        .await
    }

    fn folder(&self, digest: &str) -> Result<PathBuf> {
        let valid = !digest.is_empty() && digest.chars().all(|next| next.is_ascii_hexdigit());

        if valid { Ok(self.0.join(digest)) } else { Err(refused(digest)) }
    }
}

fn create(path: &Path, content: &[u8], mode: u32) -> io::Result<()> {
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;

    let mut file = fs::File::create_new(path)?;
    file.write_all(content)?;
    file.set_permissions(Permissions::from_mode(mode))
}

fn nested(name: &str) -> Option<&Path> {
    let path = Path::new(name);
    let inside = path.components().all(|part| matches!(part, Component::Normal(_)));

    (inside && path.components().count() > 1).then_some(path)
}

fn refused(name: &str) -> ComputerError {
    ComputerError::Refused(format!("`{name}` isn't a valid skill"))
}
