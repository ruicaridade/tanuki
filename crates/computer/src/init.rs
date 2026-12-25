use std::env;
use std::io;
use std::process::{Command, ExitCode};

use rustix::process::{Pid, Signal, WaitOptions, kill_process, wait};
use tokio::signal::unix::{SignalKind, signal};

use crate::processes::hide;

pub async fn run() -> io::Result<ExitCode> {
    hide();
    let mut children = signal(SignalKind::child())?;
    let mut terminate = signal(SignalKind::terminate())?;

    let program = Command::new(env::current_exe()?).arg("serve").spawn()?;
    let program = Pid::from_child(&program);

    loop {
        tokio::select! {
            _ = children.recv() => {
                if let Some(code) = reap(program) {
                    return Ok(code);
                }
            }
            _ = terminate.recv() => kill_process(program, Signal::TERM)?,
        }
    }
}

fn reap(program: Pid) -> Option<ExitCode> {
    while let Ok(Some((ended, status))) = wait(WaitOptions::NOHANG) {
        if ended == program {
            let code = status.exit_status().and_then(|code| u8::try_from(code).ok());
            return Some(code.map_or(ExitCode::FAILURE, ExitCode::from));
        }
    }

    None
}
