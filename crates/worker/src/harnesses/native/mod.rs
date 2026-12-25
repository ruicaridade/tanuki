mod process;
mod relay;

pub use process::{JsonLines, ProcessError};

use std::sync::Arc;

use tanuki_protocol::{HarnessMessage, HarnessResult, MessageRole, TurnUsage};
use thiserror::Error;

use crate::channel::Channel;
use crate::computer::Computer;
use crate::error::Result;
use crate::skills::SkillBundle;

const FORGOTTEN: &str = "Your earlier session of this conversation is gone, so you don't remember what was said \
                         before this message. Say so if it matters.";

#[derive(Debug, Error)]
pub enum NativeError {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("{program} rejected `{method}`")]
    Rejected { program: &'static str, method: &'static str },
    #[error("{program}'s turn failed ({reason})")]
    Failed { program: &'static str, reason: String },
    #[error("the turn reached its request limit")]
    RequestLimit,
}

pub struct Desk {
    pub instructions: String,
    pub skills: Option<Arc<SkillBundle>>,
    pub computer: Arc<Computer>,
    pub session: Option<String>,
}

impl Desk {
    pub async fn open(channel: &Channel, session_exists: &str) -> Result<Self> {
        let job = channel.assignment();
        let mut instructions = channel.collect_instructions().await?;
        let skills = SkillBundle::pack(&job.skills)?.map(Arc::new);
        let computer = Arc::new(Computer::new(channel.clone(), skills.clone()));
        computer.place_skills().await?;

        let mut session = job.state.as_str().map(str::to_owned);
        if let Some(known) = &session {
            let look = ["sh", "-c", session_exists, "sh", known].map(str::to_owned);

            if !computer.succeeds(look).await? {
                instructions = format!("{instructions}\n\n{FORGOTTEN}");
                session = None;
            }
        }

        Ok(Self { instructions, skills, computer, session })
    }
}

pub fn finished(texts: Vec<String>, output: String, session: String, usage: TurnUsage) -> HarnessResult {
    let messages = texts
        .into_iter()
        .map(|text| HarnessMessage::text(MessageRole::Request, text))
        .chain([HarnessMessage::text(MessageRole::Response, output.clone())])
        .collect();

    HarnessResult { output, usage, messages, state: session.into() }
}
