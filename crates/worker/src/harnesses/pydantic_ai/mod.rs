mod agent;
mod compaction;
mod error;
mod history;
mod journal;
mod ledger;
pub mod messages;
mod tools;
mod wire;

pub use error::AgentError;
pub use history::Snapshot;
pub use tools::dynamic;

use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use tanuki_protocol::{HarnessKind, HarnessResult, Placement, Progress, TurnUsage};

use crate::channel::Channel;
use crate::error::Result;
use crate::files::share;
use crate::harnesses::{Harness, PortableHarness};
use crate::models::{Models, Pricing};
use crate::workspaces::{Workspace, WorkspaceProvider};

use history::History;
use journal::Journal;
use ledger::Ledger;
use messages::{ModelMessage, RequestPart};
use tools::{Kit, Managed, SkillLibrary};

const RESUMED: &str = "\nThis turn resumed after an interruption. Files and processes from earlier in the turn \
                       may be missing. Check that they still exist before you rely on them.";

pub struct PydanticHarness {
    models: Box<dyn Models>,
    workspaces: Box<dyn WorkspaceProvider>,
    pricing: Pricing,
}

impl PydanticHarness {
    pub fn new(models: impl Models + 'static, workspaces: impl WorkspaceProvider + 'static) -> Self {
        Self {
            models: Box::new(models),
            workspaces: Box::new(workspaces),
            pricing: Pricing::default(),
        }
    }

    pub fn with_pricing(self, pricing: Pricing) -> Self {
        Self { pricing, ..self }
    }

    async fn share_and_answer(
        &self,
        channel: &Channel,
        workspace: Option<Arc<dyn Workspace>>,
    ) -> Result<HarnessResult> {
        let files = workspace.as_ref().map(|workspace| workspace.files());
        let shared = share(channel, files).await?;

        match self.answer(channel, workspace, &shared.instructions).await {
            Err(error) => {
                if error.is_permanent() {
                    channel.send(Progress::Failed).await?;
                }
                Err(error.into())
            }
            Ok(result) => Ok(result),
        }
    }

    async fn answer(
        &self,
        channel: &Channel,
        workspace: Option<Arc<dyn Workspace>>,
        instructions: &str,
    ) -> Result<HarnessResult, AgentError> {
        let job = channel.assignment();
        let skills = SkillLibrary::open(&job.skills)?;
        let managed = match job.isolated {
            true => None,
            false => Some(Arc::new(Managed::connect(channel).await?)),
        };

        let (mut history, spent) = history(channel)?;
        let kit = Arc::new(Kit {
            job: job.clone(),
            model: self.models.select(&job.model, job.thinking),
            instructions: complete(instructions, channel, &skills),
            ledger: Arc::new(Ledger::new(channel.clone(), self.pricing.clone(), spent)),
            managed,
            workspace,
            skills,
        });

        let agent = kit.agent(0, Some(Journal::new(channel.clone())))?;
        let output = agent.run(&mut history).await?;

        Ok(HarnessResult {
            output,
            usage: kit.ledger.spent().await,
            messages: history.transcript()?,
            state: history.state()?,
        })
    }
}

#[async_trait]
impl Harness for PydanticHarness {
    fn kind(&self) -> HarnessKind {
        HarnessKind::PydanticAi
    }

    fn supports(&self, placement: Placement) -> bool {
        self.workspaces.supports(placement)
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let job = channel.assignment();
        if !job.workspace {
            return self.share_and_answer(channel, None).await;
        }

        let workspace = self.workspaces.open(&job.session).await?;
        let result = self.share_and_answer(channel, Some(Arc::clone(&workspace))).await;
        workspace.close().await;
        result
    }
}

impl PortableHarness for PydanticHarness {}

fn history(channel: &Channel) -> Result<(History, TurnUsage), AgentError> {
    let job = channel.assignment();
    if !job.resume.is_null() {
        let snapshot = Snapshot::deserialize(&job.resume)?;
        let spent = snapshot.usage.clone().into();
        return Ok((History::new(snapshot), spent));
    }

    let messages = Option::<Vec<ModelMessage>>::deserialize(&job.state)?.unwrap_or_default();
    let mut history = History::new(Snapshot {
        messages,
        ..Snapshot::default()
    });
    history.request(vec![RequestPart::user(&job.text)]);

    Ok((
        history,
        TurnUsage {
            cost_usd: None,
            ..TurnUsage::ZERO
        },
    ))
}

fn complete(instructions: &str, channel: &Channel, skills: &SkillLibrary) -> String {
    let job = channel.assignment();
    let mut instructions = instructions.to_owned();

    if let Some(schema) = &job.output_schema {
        instructions.push_str(&format!("\nReturn only JSON conforming to {schema}"));
    }
    if !job.resume.is_null() && job.workspace {
        instructions.push_str(RESUMED);
    }
    if !job.isolated && !skills.is_empty() {
        instructions.push_str(&skills.catalogue());
    }

    instructions
}
