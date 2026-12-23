mod command;
mod messages;
mod session;
mod turn;

use std::path::PathBuf;

use async_trait::async_trait;
use tanuki_protocol::{HarnessKind, HarnessResult};

use crate::channel::Channel;
use crate::error::Result;
use crate::harnesses::Harness;
use crate::harnesses::native::Desk;
use crate::skills::SkillError;

use session::Session;

const PROGRAM: &str = "Claude";

pub struct Claude {
    root: PathBuf,
    executable: PathBuf,
}

impl Claude {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            executable: PathBuf::from("claude"),
        }
    }

    pub fn with_executable(self, executable: PathBuf) -> Self {
        Self { executable, ..self }
    }
}

#[async_trait]
impl Harness for Claude {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Claude
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let job = channel.assignment();
        let desk = Desk::open(&self.root, channel).await?;
        let skills = command::skills(&desk)?;
        let command = command::build(&self.executable, channel, &desk, &skills).map_err(SkillError::from)?;

        let mut session = Session::start(command, &skills, !job.isolated).await?;
        session.ask(&job.text).await?;
        let result = turn::follow(&mut session, channel).await?;

        session.close().await;
        Ok(result)
    }
}
