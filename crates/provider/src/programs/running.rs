use std::io;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::process::{Child, Command};
use tokio::runtime::Handle;

pub struct Running(Option<Process>);

struct Process {
    child: Child,
    held: Box<dyn Send + Sync>,
}

impl Running {
    pub fn start(mut command: Command, held: impl Send + Sync + 'static) -> io::Result<Self> {
        let child = command.process_group(0).kill_on_drop(true).spawn()?;
        Ok(Self(Some(Process { child, held: Box::new(held) })))
    }

    pub fn child(&mut self) -> &mut Child {
        &mut self.0.as_mut().expect("the process is only taken when this is dropped").child
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let (Some(process), Ok(runtime)) = (self.0.take(), Handle::try_current()) {
            runtime.spawn(process.end());
        }
    }
}

impl Process {
    async fn end(mut self) {
        let group = self.child.id().and_then(|id| Pid::from_raw(i32::try_from(id).ok()?));
        if let Some(group) = group {
            kill_process_group(group, Signal::KILL).ok();
        }

        self.child.kill().await.ok();
        drop(self.held);
    }
}
