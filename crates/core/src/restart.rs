use std::env;
use std::os::unix::process::CommandExt;
use std::process::Command;

use tanuki::Result;
use tokio::sync::watch;

#[derive(Default)]
pub struct Restart(watch::Sender<bool>);

impl Restart {
    pub fn request(&self) {
        self.0.send_replace(true);
    }

    pub fn is_requested(&self) -> bool {
        *self.0.borrow()
    }

    pub async fn requested(&self) {
        let _ = self.0.subscribe().wait_for(|requested| *requested).await;
    }
}

pub fn replace_process() -> Result {
    let program = env::current_exe()?;
    Err(Command::new(program).args(env::args_os().skip(1)).exec().into())
}
