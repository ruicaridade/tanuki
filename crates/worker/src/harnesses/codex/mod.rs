mod server;
mod thread;
mod turn;

use async_trait::async_trait;
use tanuki_protocol::{AgentLogin, HarnessKind, HarnessResult, JobStart};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::native::{Desk, JsonLines, NativeError};

use server::Server;

const PROGRAM: &str = "Codex";
const SESSION_EXISTS: &str = r#"find "$HOME/.codex/sessions" -name "*$1*" | grep -q ."#;

pub struct Codex {
    program: String,
}

impl Default for Codex {
    fn default() -> Self {
        Self { program: "tanuki-codex".to_owned() }
    }
}

impl Codex {
    pub fn with_program(program: impl Into<String>) -> Self {
        Self { program: program.into() }
    }
}

#[async_trait]
impl Harness for Codex {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Codex
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let desk = Desk::open(channel, SESSION_EXISTS).await?;
        let start = JobStart {
            arguments: vec![self.program.clone(), "app-server".to_owned()],
            login: Some(AgentLogin::Codex),
            ..JobStart::default()
        };

        let process = JsonLines::start(PROGRAM, channel, desk.computer.clone(), start).await;
        let mut server = Server::start(process.map_err(NativeError::from)?, desk.skills.as_deref()).await?;
        let turn = thread::begin(&mut server, channel, &desk).await?;
        let result = turn::follow(&mut server, channel, turn).await?;

        server.close().await;
        Ok(result)
    }
}
