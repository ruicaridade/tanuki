use std::env;
use std::fs::{self, DirBuilder};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};

use uuid::Uuid;

const LOGIN: &str = "auth.json";
const SESSIONS: &str = "sessions";

pub fn account() -> Option<PathBuf> {
    let configured = env::var_os("CODEX_HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    configured.or_else(|| env::home_dir().map(|home| home.join(".codex")))
}

pub fn prepare(root: &Path, account: Option<&Path>) -> io::Result<PathBuf> {
    let home = std::path::absolute(root)?.join("codex");
    private_folder(&home)?;

    if let Some(account) = account {
        let account = std::path::absolute(account)?;
        private_folder(&account.join(SESSIONS))?;

        for name in [LOGIN, SESSIONS] {
            link(&account.join(name), &home.join(name))?;
        }
    }

    Ok(home)
}

fn private_folder(folder: &Path) -> io::Result<()> {
    DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

fn link(target: &Path, place: &Path) -> io::Result<()> {
    match fs::read_link(place) {
        Ok(current) if current == target => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let fresh = place.with_added_extension(Uuid::now_v7().simple().to_string());
    symlink(target, &fresh)?;
    fs::rename(&fresh, place)
}
