use std::fs;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use command_fds::{CommandFdExt, FdMapping};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tempfile::NamedTempFile;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;

use crate::browser::pipe::{Notification, Pipe};
use crate::jobs::{shared_environment, spawn_apart};

const PROFILE: &str = ".browser";
const KEPT: &str = "tanuki.json";
const READS_CALLS: i32 = 3;
const WRITES_ANSWERS: i32 = 4;
const COOKIE_FIELDS: [&str; 12] = [
    "name",
    "value",
    "domain",
    "path",
    "secure",
    "httpOnly",
    "sameSite",
    "priority",
    "sameParty",
    "sourceScheme",
    "sourcePort",
    "partitionKey",
];

pub struct Launched {
    pub process: Child,
    pub pipe: Pipe,
    pub notifications: mpsc::UnboundedReceiver<Notification>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Kept {
    pub address: Option<String>,
    pub cookies: Vec<Map<String, Value>>,
}

impl Kept {
    pub fn with_cookies(address: Option<String>, cookies: &Value) -> Self {
        let cookies = cookies.as_array().into_iter().flatten().filter_map(Value::as_object);
        let temporary = cookies.filter(|cookie| cookie.get("session") == Some(&Value::Bool(true)));
        let cookies = temporary.map(|cookie| {
            let kept = cookie.iter().filter(|(field, _)| COOKIE_FIELDS.contains(&field.as_str()));
            kept.map(|(field, value)| (field.clone(), value.clone())).collect()
        });

        Self { address, cookies: cookies.collect() }
    }

    pub fn read(profile: &Path) -> Self {
        let content = fs::read(profile.join(KEPT)).unwrap_or_default();
        serde_json::from_slice(&content).unwrap_or_default()
    }

    pub fn write(&self, profile: &Path) -> io::Result<()> {
        let mut file = NamedTempFile::new_in(profile)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(profile.join(KEPT))?;
        Ok(())
    }
}

pub fn prepare_profile(home: &Path) -> io::Result<PathBuf> {
    let profile = home.join(PROFILE);
    fs::DirBuilder::new().recursive(true).mode(0o700).create(&profile)?;
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700))?;

    for lock in ["SingletonLock", "SingletonCookie", "SingletonSocket"] {
        fs::remove_file(profile.join(lock)).ok();
    }

    Ok(profile)
}

pub fn launch(program: &Path, home: &Path, profile: &Path, screen: (u32, u32)) -> io::Result<Launched> {
    let (reads_calls, calls) = io::pipe()?;
    let (answers, writes_answers) = io::pipe()?;
    let mut command = Command::new(program);

    command
        .arg("--remote-debugging-pipe")
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--window-size={},{}", screen.0, screen.1))
        .args([
            "--headless",
            "--no-sandbox",
            "--password-store=basic",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-breakpad",
            "--disable-component-update",
            "--disable-sync",
            "--mute-audio",
        ])
        .env_clear()
        .envs(shared_environment())
        .env("HOME", home)
        .current_dir(home)
        .process_group(0)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .fd_mappings(vec![
            FdMapping { parent_fd: OwnedFd::from(reads_calls), child_fd: READS_CALLS },
            FdMapping { parent_fd: OwnedFd::from(writes_answers), child_fd: WRITES_ANSWERS },
        ])
        .map_err(io::Error::other)?;

    let process = spawn_apart(command)?;
    let (pipe, notifications) = Pipe::open(calls.into(), answers.into())?;
    Ok(Launched { process, pipe, notifications })
}
