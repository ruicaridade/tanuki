mod server;
mod thread;
mod turn;

use std::path::PathBuf;

use async_trait::async_trait;
use tanuki_protocol::{HarnessKind, HarnessResult};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::native::{Desk, child};

use server::Server;

const PROGRAM: &str = "Codex";

pub struct Codex {
    root: PathBuf,
    executable: PathBuf,
}

impl Codex {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            executable: PathBuf::from("codex"),
        }
    }

    pub fn with_executable(self, executable: PathBuf) -> Self {
        Self { executable, ..self }
    }
}

#[async_trait]
impl Harness for Codex {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Codex
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let desk = Desk::open(&self.root, channel).await?;
        let mut command = child(&self.executable, &desk.folder);
        command.arg("app-server");

        let mut server = Server::start(command, &desk.skills.root()).await?;
        let turn = thread::begin(&mut server, channel, &desk).await?;
        let result = turn::follow(&mut server, channel, turn).await?;

        server.close().await;
        Ok(result)
    }
}
