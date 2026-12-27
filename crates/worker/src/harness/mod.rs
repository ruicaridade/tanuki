mod agent;
mod compaction;
mod error;
mod journal;
mod ledger;
mod tools;
mod transcript;
mod turn;

pub use error::AgentError;
pub use transcript::transcript;

use std::sync::Arc;

use async_trait::async_trait;
use rig_agent::tool::ToolSet;
use serde_json::Value;
use tanuki_protocol::{AccountKind, HarnessResult, ModelChoice, Progress, TurnUsage};
use tanuki_provider::{ModelRequest, Provider, Session};

use crate::channel::Channel;
use crate::computer::Computer;
use crate::error::Result;
use crate::skills::SkillBundle;

use journal::Journal;
use ledger::Ledger;
use tools::{Kit, SkillLibrary, core_tools};
use turn::Turn;

const RESUMED: &str = "\nThis turn resumed after an interruption. A command that was running may have been \
                       stopped or may have finished. Check before you run it again.";

#[async_trait]
pub trait Harness: Send + Sync {
    async fn models(&self) -> Result<Vec<ModelChoice>> {
        Ok(Vec::new())
    }

    fn takes_unlisted(&self) -> bool {
        false
    }

    fn account(&self) -> Option<AccountKind> {
        None
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult>;
}

pub async fn run_monitored(harness: &dyn Harness, channel: &Channel) -> Result<HarnessResult> {
    tokio::select! {
        result = harness.run(channel) => result,
        error = channel.beat() => Err(error.into()),
        error = channel.narrate() => Err(error.into()),
    }
}

pub struct RigHarness {
    provider: Arc<dyn Provider>,
}

impl RigHarness {
    pub fn new(provider: Arc<dyn Provider>) -> Self {
        Self { provider }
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

        let (mut turn, spent) = self.open(channel)?;
        let wanted = ModelRequest { model: &job.model, thinking: job.thinking.as_ref(), bot: job.bot };
        let model = self.provider.select(wanted)?;
        let kit = Arc::new(Kit {
            job: job.clone(),
            ledger: Arc::new(Ledger::new(channel.clone(), model.clone(), spent)),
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

    fn open(&self, channel: &Channel) -> Result<(Turn, TurnUsage), AgentError> {
        let job = channel.assignment();

        if !job.resume.is_null() {
            let checkpoint = self.provider.open_checkpoint(&job.resume)?;
            let spent = checkpoint.usage;
            return Ok((Turn::resume(checkpoint)?, spent));
        }

        let session = match &job.state {
            Value::Null => Session::default(),
            saved => self.provider.open_session(saved)?,
        };
        Ok((Turn::start(session, &job.text)?, TurnUsage { cost_usd: None, ..TurnUsage::ZERO }))
    }
}

#[async_trait]
impl Harness for RigHarness {
    async fn models(&self) -> Result<Vec<ModelChoice>> {
        Ok(self.provider.models().await?)
    }

    fn takes_unlisted(&self) -> bool {
        self.provider.takes_unlisted()
    }

    fn account(&self) -> Option<AccountKind> {
        self.provider.accounts().map(|accounts| accounts.kind())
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
            channel.send(Progress::Failed { reason: error.told() }).await?;
        }
        Ok(answered?)
    }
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
