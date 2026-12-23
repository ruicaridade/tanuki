mod process;

pub use process::{JsonLines, ProcessError, child};

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tanuki_protocol::{Assignment, HarnessMessage, HarnessResult, MessageRole, Placement, TurnUsage};
use thiserror::Error;

use crate::channel::Channel;
use crate::directory::directory;
use crate::error::{Result, WorkerError};
use crate::files::{LocalFiles, Shared, WorkspaceFiles, share};
use crate::skills::Skills;

#[derive(Debug, Error)]
pub enum NativeError {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("{program} rejected `{method}`")]
    Rejected {
        program: &'static str,
        method: &'static str,
    },
    #[error("{program}'s turn failed ({reason})")]
    Failed { program: &'static str, reason: String },
    #[error("the turn reached its request limit")]
    RequestLimit,
}

pub struct Desk {
    pub folder: PathBuf,
    pub skills: Skills,
    pub shared: Shared,
}

impl Desk {
    pub async fn open(root: &Path, channel: &Channel) -> Result<Self> {
        let job = channel.assignment();
        if job.placement != Placement::default() {
            return Err(WorkerError::Mismatch("local environment and workspace"));
        }

        let folder = directory(root, &job.session)?;
        let skills = Skills::materialize(&job.skills)?;
        let files = job
            .workspace
            .then(|| Arc::new(LocalFiles::new(folder.clone())) as Arc<dyn WorkspaceFiles>);
        let shared = share(channel, files).await?;

        Ok(Self {
            folder,
            skills,
            shared,
        })
    }
}

pub fn session(job: &Assignment) -> Option<&str> {
    job.state.as_str()
}

pub fn finished(texts: Vec<String>, output: String, session: String, usage: TurnUsage) -> HarnessResult {
    let messages = texts
        .into_iter()
        .map(|text| HarnessMessage::text(MessageRole::Request, text))
        .chain([HarnessMessage::text(MessageRole::Response, output.clone())])
        .collect();

    HarnessResult {
        output,
        usage,
        messages,
        state: session.into(),
    }
}
