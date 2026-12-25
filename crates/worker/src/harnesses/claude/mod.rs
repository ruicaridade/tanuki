mod command;
mod messages;
mod session;
mod turn;

use async_trait::async_trait;
use tanuki_protocol::{HarnessKind, HarnessResult};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::native::{Desk, JsonLines, NativeError};

use session::Session;

const PROGRAM: &str = "Claude";
const SESSION_EXISTS: &str = r#"ls "$HOME"/.claude/projects/*/"$1".jsonl"#;

pub struct Claude {
    program: String,
}

impl Default for Claude {
    fn default() -> Self {
        Self { program: "claude".to_owned() }
    }
}

impl Claude {
    pub fn with_program(program: impl Into<String>) -> Self {
        Self { program: program.into() }
    }
}

#[async_trait]
impl Harness for Claude {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Claude
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let job = channel.assignment();
        let desk = Desk::open(channel, SESSION_EXISTS).await?;
        let skills = command::skills(&desk);
        let start = command::build(&self.program, job, &desk, &skills);

        let process = JsonLines::start(PROGRAM, channel, desk.computer, start).await;
        let process = process.map_err(NativeError::from)?;
        let mut session = Session::start(process, &skills, !job.isolated).await?;
        session.ask(&job.text).await?;
        let result = turn::follow(&mut session, channel).await?;

        session.close().await;
        Ok(result)
    }
}
