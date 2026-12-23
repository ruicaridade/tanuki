use serde::{Deserialize, Serialize};
use serde_json::Value;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessResult, TurnUsage};
use tanuki::turn::HarnessTurn;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Saved {
    Completed { result: HarnessResult, position: usize, participants: Vec<Option<Uuid>> },
    Running { state: Value, usage: TurnUsage, position: usize, participants: Vec<Option<Uuid>> },
}

pub struct TurnRecord<'a> {
    pub resumable: bool,
    pub state: Value,
    turn: &'a HarnessTurn,
    step: String,
}

impl<'a> TurnRecord<'a> {
    pub fn new(turn: &'a HarnessTurn, runtime: &str, resumable: bool) -> Result<Self> {
        let step = turn.journal.next_step(&format!("runtime:{runtime}"))?;
        Ok(Self { resumable, state: Value::Null, turn, step })
    }

    pub fn restore(&mut self) -> Result<Option<HarnessResult>> {
        let Some(saved) = self.turn.journal.recorded(&self.step) else {
            return Ok(None);
        };

        let (usage, position, participants, result) = match serde_json::from_str(&saved)? {
            Saved::Completed { result, position, participants } => {
                (result.usage, position, participants, Some(result))
            }
            Saved::Running { state, usage, position, participants } => {
                self.state = state;
                (usage, position, participants, None)
            }
        };

        self.turn.journal.resume(position);
        self.turn.context.participants.join(participants);
        self.turn.report_usage(usage, Some(&self.step));
        Ok(result)
    }

    pub async fn open(&self) -> Result {
        let journal = &self.turn.journal;

        if !self.resumable {
            journal.reserve(&self.step).await?;
        } else if journal.recorded(&self.step).is_none() {
            journal.save(&self.step, &self.running()?).await?;
        }

        Ok(())
    }

    pub async fn checkpoint(&mut self, state: Value) -> Result {
        self.state = state;
        self.turn.journal.finish(&self.step, &self.running()?).await
    }

    pub async fn complete(&self, mut result: HarnessResult) -> Result<HarnessResult> {
        if result.usage.cost_usd.is_none() && !self.turn.usage.entries().fresh.is_empty() {
            result.usage.cost_usd = self.usage().cost_usd;
        }

        let completed = Saved::Completed {
            result: result.clone(),
            position: self.turn.journal.position(),
            participants: self.turn.context.participants.all(),
        };
        self.turn.journal.finish(&self.step, &serde_json::to_string(&completed)?).await?;
        Ok(result)
    }

    fn running(&self) -> Result<String> {
        Ok(serde_json::to_string(&Saved::Running {
            state: self.state.clone(),
            usage: self.usage(),
            position: self.turn.journal.position(),
            participants: self.turn.context.participants.all(),
        })?)
    }

    fn usage(&self) -> TurnUsage {
        let entries = self.turn.usage.entries();
        entries.restored.into_iter().chain(entries.fresh).sum()
    }
}
