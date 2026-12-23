mod agent;
mod compaction;
mod error;
mod journal;
mod ledger;
mod python_sessions;
mod session;
mod tools;
mod transcript;
mod turn;

pub use error::AgentError;
pub use session::{Checkpoint, Session};
pub use transcript::transcript;

use std::sync::Arc;

use async_trait::async_trait;
use rig_agent::tool::ToolSet;
use tanuki_protocol::{HarnessKind, HarnessResult, Placement, Progress, TurnUsage};

use crate::channel::Channel;
use crate::error::Result;
use crate::files::share;
use crate::harnesses::{Harness, PortableHarness};
use crate::models::{Models, Pricing};
use crate::workspaces::{Workspace, WorkspaceProvider};

use journal::Journal;
use ledger::Ledger;
use tools::{Kit, SkillLibrary, core_tools};
use turn::Turn;

const RESUMED: &str = "\nThis turn resumed after an interruption. Files and processes from earlier in the turn \
                       may be missing. Check that they still exist before you rely on them.";

pub struct RigHarness {
    models: Box<dyn Models>,
    workspaces: Box<dyn WorkspaceProvider>,
    pricing: Pricing,
}

impl RigHarness {
    pub fn new(models: impl Models + 'static, workspaces: impl WorkspaceProvider + 'static) -> Self {
        Self { models: Box::new(models), workspaces: Box::new(workspaces), pricing: Pricing::default() }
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
            true => ToolSet::default(),
            false => core_tools(channel).await?,
        };

        let (mut turn, spent) = open(channel)?;
        let model = self.models.select(&job.model, job.thinking);
        let kit = Arc::new(Kit {
            job: job.clone(),
            ledger: Arc::new(Ledger::new(channel.clone(), model.clone(), self.pricing.clone(), spent)),
            model,
            instructions: complete(instructions, channel, &skills),
            managed,
            workspace,
            skills,
        });

        let agent = kit.agent(0, Some(Journal::new(channel.clone())))?;
        let output = agent.run(&mut turn).await?;

        Ok(HarnessResult {
            output,
            usage: kit.ledger.spent().await,
            messages: transcript(&turn.own_messages())?,
            state: serde_json::to_value(turn.session())?,
        })
    }
}

#[async_trait]
impl Harness for RigHarness {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Rig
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

impl PortableHarness for RigHarness {}

fn open(channel: &Channel) -> Result<(Turn, TurnUsage), AgentError> {
    let job = channel.assignment();
    if job.resume.is_null() {
        return Ok((
            Turn::start(Session::open(&job.state)?, &job.text)?,
            TurnUsage { cost_usd: None, ..TurnUsage::ZERO },
        ));
    }

    let checkpoint = Checkpoint::open(&job.resume)?;
    let spent = checkpoint.usage;
    Ok((Turn::resume(checkpoint)?, spent))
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
