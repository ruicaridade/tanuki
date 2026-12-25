use std::env;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::thread;

use landlock::{
    AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetError,
    path_beneath_rules,
};
use tanuki_protocol::JobStart;
use tokio::process::{Child, Command};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::error::{ComputerError, Result};
use crate::processes::JOB_VARIABLE;
use crate::settings::PRIVATE_VARIABLES;

pub fn spawn(id: Uuid, start: &JobStart, home: &Path, log: Option<&File>) -> Result<Child> {
    let mut command = command(id, start, home)?;

    match log {
        Some(log) => {
            command.stdout(log.try_clone()?).stderr(log.try_clone()?).stdin(Stdio::null());
        }
        None => {
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        }
    }

    spawn_apart(command)
        .map_err(|error| ComputerError::Refused(format!("`{}` couldn't start: {error}", start.arguments[0])))
}

pub fn spawn_apart(mut command: Command) -> io::Result<Child> {
    let runtime = Handle::current();
    let apart = move || {
        keep_apart().ok();
        let _entered = runtime.enter();
        command.spawn()
    };

    thread::scope(|threads| threads.spawn(apart).join())
        .map_err(|_| io::Error::other("the program's thread failed"))?
}

pub fn shared_environment() -> impl Iterator<Item = (OsString, OsString)> {
    env::vars_os().filter(|(name, _)| {
        let name = name.to_string_lossy();
        !PRIVATE_VARIABLES.iter().any(|private| name.starts_with(private))
    })
}

fn command(id: Uuid, start: &JobStart, home: &Path) -> Result<Command> {
    let (program, arguments) = start
        .arguments
        .split_first()
        .ok_or_else(|| ComputerError::Refused("a job needs a program".to_owned()))?;
    let folder = home.join(start.folder.as_deref().unwrap_or_default());
    if !folder.is_dir() {
        return Err(ComputerError::Refused(format!("there is no folder {}", folder.display())));
    }

    let mut command = Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .envs(shared_environment())
        .env("HOME", home)
        .env("PWD", &folder)
        .envs(&start.environment)
        .env(JOB_VARIABLE, id.to_string())
        .current_dir(&folder)
        .process_group(0);

    Ok(command)
}

fn keep_apart() -> Result<(), RulesetError> {
    let access = AccessFs::Execute | AccessFs::Refer;

    Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(access)?
        .create()?
        .add_rules(path_beneath_rules(["/"], access))?
        .restrict_self()?;

    Ok(())
}
