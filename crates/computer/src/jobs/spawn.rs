use std::env;
use std::fs::OpenOptions;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::thread;

use landlock::{
    AccessFs, CompatLevel, Compatible, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetError,
    path_beneath_rules,
};
use tanuki_protocol::{JobKind, JobStart, TOOLS_SOCKET_VARIABLE};
use tokio::process::{Child, Command};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::error::{ComputerError, Result};
use crate::processes::JOB_VARIABLE;
use crate::settings::PRIVATE_VARIABLES;

pub fn spawn(id: Uuid, start: &JobStart, home: &Path, run: &Path, log: Option<&Path>) -> Result<Child> {
    let mut command = command(id, start, home, run)?;

    match log {
        Some(log) => {
            let log = OpenOptions::new().create(true).append(true).open(log)?;
            command.stdout(log.try_clone()?).stderr(log).stdin(Stdio::null());
        }
        None => {
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        }
    }

    let runtime = Handle::current();
    let apart = move || {
        keep_apart().ok();
        let _entered = runtime.enter();
        command.spawn()
    };

    thread::scope(|threads| threads.spawn(apart).join())
        .map_err(|_| io::Error::other("the job's thread failed"))?
        .map_err(|error| ComputerError::Refused(format!("`{}` couldn't start: {error}", start.arguments[0])))
}

fn command(id: Uuid, start: &JobStart, home: &Path, run: &Path) -> Result<Command> {
    let (program, arguments) = start
        .arguments
        .split_first()
        .ok_or_else(|| ComputerError::Refused("a job needs a program".to_owned()))?;
    let folder = home.join(start.folder.as_deref().unwrap_or_default());
    if !folder.is_dir() {
        return Err(ComputerError::Refused(format!("there is no folder {}", folder.display())));
    }

    let shared = env::vars_os().filter(|(name, _)| {
        let name = name.to_string_lossy();
        !PRIVATE_VARIABLES.iter().any(|private| name.starts_with(private))
    });

    let mut command = Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .envs(shared)
        .env("HOME", home)
        .env("PWD", &folder)
        .envs(&start.environment)
        .env(JOB_VARIABLE, id.to_string())
        .current_dir(&folder)
        .process_group(0);
    if start.kind == JobKind::Agent {
        command.env(TOOLS_SOCKET_VARIABLE, run.join("tools.sock"));
    }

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
