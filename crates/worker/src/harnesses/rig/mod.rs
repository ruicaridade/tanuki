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
use tanuki_protocol::{HarnessKind, HarnessResult, Progress, TurnUsage};

use crate::channel::Channel;
use crate::computer::Computer;
use crate::error::Result;
use crate::harnesses::Harness;
use crate::models::{Models, Pricing};
use crate::skills::SkillBundle;

use journal::Journal;
use ledger::Ledger;
use tools::{Kit, SkillLibrary, core_tools};
use turn::Turn;

const RESUMED: &str = "\nThis turn resumed after an interruption. A command that was running may have been \
                       stopped or may have finished. Check before you run it again.";

pub struct RigHarness {
    models: Box<dyn Models>,
    pricing: Pricing,
}

impl RigHarness {
    pub fn new(models: impl Models + 'static) -> Self {
        Self { models: Box::new(models), pricing: Pricing::default() }
    }

    pub fn with_pricing(self, pricing: Pricing) -> Self {
        Self { pricing, ..self }
    }

    async fn answer(
        &self,
        channel: &Channel,
        computer: Option<Arc<Computer>>,
        instructions: &str,
    ) -> Result<HarnessResult, AgentError> {
        let job = channel.assignment();
        let folder = computer.as_ref().and_then(|computer| Some(computer.skills.as_ref()?.root()));
        let skills = SkillLibrary::open(&job.skills, folder)?;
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
            computer,
            skills,
        });

        let agent = kit.agent(0, Some(Journal::new(channel.clone())))?;
        let output = agent.run(&mut turn).await?;

        Ok(HarnessResult {
            output,
            usage: kit.ledger.spent().await,
            messages: transcript(&turn.own_messages())?,
            state: serde_json::to_value(turn.close())?,
        })
    }
}

#[async_trait]
impl Harness for RigHarness {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Rig
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        let job = channel.assignment();
        let instructions = channel.collect_instructions().await?;
        let skills = SkillBundle::pack(&job.skills)?.map(Arc::new);
        let computer = job.computer.then(|| Arc::new(Computer::new(channel.clone(), skills)));

        let answered = self.answer(channel, computer.clone(), &instructions).await;
        if let Some(computer) = computer {
            computer.end_turn_if_awake().await;
        }

        if let Err(error) = &answered
            && error.is_permanent()
        {
            channel.send(Progress::Failed).await?;
        }
        Ok(answered?)
    }
}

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
    if !job.resume.is_null() && job.computer {
        instructions.push_str(RESUMED);
    }
    if !job.isolated && !skills.is_empty() {
        instructions.push_str(&skills.catalogue());
    }

    instructions
}
