use secrecy::ExposeSecret;
use tanuki::prelude::*;
use tanuki::protocol::{Assignment, HarnessResult, Progress, Receipt, RuntimeEvent, TurnUsage, VERSION};
use tanuki::queries::activity as activities;
use tanuki::turn::{ControlStopped, HarnessTurn};
use tokio::time::timeout;

use crate::calls::ToolCalls;
use crate::dispatcher::{Dispatcher, Offer, SILENCE_LIMIT};
use crate::errors::{DispatchError, WorkerError};
use crate::lease::{Claim, Message, Reply};
use crate::receipts::Receipts;
use crate::record::TurnRecord;
use crate::skills::bundle;

const REASON_LIMIT: usize = 500;

pub struct RemoteTurn<'a> {
    turn: &'a HarnessTurn,
    dispatcher: &'a Dispatcher,
    offer: Offer<'a>,
    record: TurnRecord<'a>,
    calls: ToolCalls<'a>,
    receipts: Receipts,
    notes: Option<String>,
    charge: Option<Uuid>,
    result: Option<HarnessResult>,
}

impl<'a> RemoteTurn<'a> {
    pub fn new(
        turn: &'a HarnessTurn,
        dispatcher: &'a Dispatcher,
        offer: Offer<'a>,
        record: TurnRecord<'a>,
        notes: Option<String>,
    ) -> Self {
        Self {
            turn,
            dispatcher,
            offer,
            record,
            calls: ToolCalls::new(turn),
            receipts: Receipts::default(),
            notes,
            charge: None,
            result: None,
        }
    }

    pub async fn run(mut self, claim: Claim, seconds: f64) -> Result<HarnessResult> {
        self.turn.budget.check().await?;
        let assignment = self.assignment(seconds)?;
        self.record.open().await?;

        if !self.record.state.is_null() {
            let context = &self.turn.context;
            context.events.emit(BotTurnResumed { bot_id: context.bot.id }).await?;
        }

        if self.offer.lease.revoked.is_cancelled() {
            return Err(DispatchError::Refused("Assignment revoked").into());
        }

        let lost = DispatchError::Interrupted("Worker stopped responding");
        claim.assign.send(assignment).map_err(|_| lost)?;

        self.converse(claim.worker).await
    }

    fn assignment(&self, seconds: f64) -> Result<Assignment> {
        let turn = self.turn;
        let config = &turn.context.bot.config;
        let tools = config.builtin_tools.iter().filter(|_| !turn.isolated);

        Ok(Assignment {
            skills: bundle(&turn.skills)?,
            version: VERSION,
            runtime: self.dispatcher.settings.name.clone(),
            execution: turn.journal.request_id(),
            bot: turn.context.bot.id,
            lease: self.offer.lease.token.expose_secret().to_owned(),
            tools_token: self.offer.lease.tools_token.expose_secret().to_owned(),
            model: turn.model.choice.model_id.clone(),
            session: turn.context.session_id.clone(),
            instructions: turn.instructions.clone(),
            text: turn.text.clone(),
            state: turn.state.clone(),
            resume: self.record.state.clone(),
            thinking: turn.model.thinking(config.thinking.as_ref()).cloned(),
            builtin_tools: tools.map(ToString::to_string).collect(),
            isolated: turn.isolated,
            live: turn.live,
            sends_messages: turn.sends_messages,
            computer: turn.computer.is_some(),
            output_schema: turn.output.as_ref().map(|output| (output.schema)()),
            timeout: seconds,
            request_limit: turn.request_limit,
        })
    }

    async fn converse(&mut self, worker: Uuid) -> Result<HarnessResult> {
        loop {
            self.turn.journal.db().commit().await?;
            let message = self.receive().await?;
            self.offer.saw(worker);
            self.turn.budget.check().await?;
            self.turn.journal.db().commit().await?;

            match message {
                Message::Call(request, reply) => {
                    let answer = self.calls.answer(request, &self.offer, &self.record).await;
                    respond(reply, answer)?;
                }
                Message::Event(event, reply) => {
                    let receipt = self.acknowledge(&event).await;

                    if respond(reply, receipt)?
                        && let Some(result) = self.outcome(&event.progress)?
                    {
                        return Ok(result);
                    }
                }
            }
        }
    }

    async fn receive(&mut self) -> Result<Message> {
        let lease = &mut self.offer.lease;

        tokio::select! {
            biased;
            () = lease.revoked.cancelled() => Err(DispatchError::Refused("Worker revoked").into()),
            message = timeout(SILENCE_LIMIT, lease.inbox.recv()) => {
                let silent = DispatchError::Interrupted("Worker stopped responding");
                Ok(message.ok().flatten().ok_or(silent)?)
            }
        }
    }

    async fn acknowledge(&mut self, event: &RuntimeEvent) -> Result<Receipt> {
        if let Some(known) = self.receipts.find(event)? {
            return Ok(known.clone());
        }

        let receipt = self.handle(event).await?;
        self.receipts.add(event, receipt.clone())?;

        if self.result.is_some() {
            let (execution, token) = (self.turn.journal.request_id(), self.offer.lease.token.clone());
            self.dispatcher.finals.add(execution, token, event, receipt.clone())?;
        }

        Ok(receipt)
    }

    async fn handle(&mut self, event: &RuntimeEvent) -> Result<Receipt> {
        let mut receipt = Receipt::new(event.sequence);

        match &event.progress {
            Progress::Ready => receipt.instructions = self.notes.clone(),
            Progress::Steer => {
                if let Some(steer) = &self.turn.steer {
                    let steering = steer().await?;
                    receipt.steering = steering.texts;
                    receipt.ended = steering.ended;
                }
            }
            Progress::Request => {
                self.charge = self.turn.budget.reserve().await?;
                self.turn.journal.db().commit().await?;
            }
            Progress::Checkpoint(state) => self.record.checkpoint(state.clone()).await?,
            Progress::UsageUpdated(usage) => self.settle(*usage).await?,
            Progress::Activity(activity) if self.turn.live => {
                let (db, request_id) = (self.turn.journal.db(), self.turn.journal.request_id());
                let activity = activity.clone();
                let told = if self.turn.sends_messages { activity.without_text() } else { activity };
                activities::update_turn_activity(db, request_id, &told.bounded()).await?;
            }
            Progress::Completed(result) => self.result = Some(self.record.complete(result.clone()).await?),
            Progress::Started
            | Progress::Activity(_)
            | Progress::Heartbeat
            | Progress::Failed { .. }
            | Progress::Interrupted => {}
        }

        Ok(receipt)
    }

    fn outcome(&mut self, progress: &Progress) -> Result<Option<HarnessResult>> {
        match progress {
            Progress::Interrupted => Err(DispatchError::Interrupted("Remote execution interrupted").into()),
            Progress::Failed { reason: Some(reason) } => {
                let reason: String = reason.chars().take(REASON_LIMIT).collect();
                Err(ControlStopped::new(reason).into())
            }
            Progress::Failed { reason: None } => {
                Err(DispatchError::Refused("Remote execution failed").into())
            }
            _ => Ok(self.result.take()),
        }
    }

    async fn settle(&mut self, usage: TurnUsage) -> Result {
        self.turn.report_usage(usage, None);

        if let Some(charge) = self.charge.take() {
            self.turn.budget.settle(charge, usage.cost_usd).await?;
            self.turn.journal.db().commit().await?;
        }

        Ok(())
    }
}

fn respond<T>(reply: Reply<T>, answer: Result<T>) -> Result<bool> {
    match answer {
        Ok(answer) => {
            let _ = reply.send(Ok(answer));
            Ok(true)
        }
        Err(error) if matches!(error.find(), Some(WorkerError::MessageConflict)) => {
            let _ = reply.send(Err(WorkerError::MessageConflict));
            Ok(false)
        }
        Err(error) => Err(error),
    }
}
