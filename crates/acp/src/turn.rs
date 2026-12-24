use std::sync::Arc;
use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tracing::warn;
use uuid::Uuid;

use crate::approvals::{Approvals, Verdict};
use crate::client::{Entry, Reply, ReplyStatus, TanukiClient, TaskStatus};
use crate::editor::Editor;
use crate::errors::{AdapterError, Result};
use crate::narration::Narration;
use crate::protocol::{Dialect, State, StopReason, Update};
use crate::team::Team;

pub const RETRY_INTERVAL: Duration = Duration::from_secs(5);

const APPROVAL_INTERVAL: Duration = Duration::from_secs(10);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(700);
const RETRIES: u32 = 60;
const STOPPED: &str = "stopped";
const HAND_OFF: &str = "hand_off";

pub struct Turn {
    client: Arc<TanukiClient>,
    editor: Arc<Editor>,
    session: String,
    bot: String,
    message_id: Uuid,
    narration: Narration,
    team: Team,
    approvals: Approvals,
    state: Option<State>,
    announced: bool,
}

impl Turn {
    pub fn new(
        client: Arc<TanukiClient>,
        editor: Arc<Editor>,
        session: String,
        bot: String,
        message_id: Uuid,
    ) -> Self {
        Self {
            narration: Narration::new(editor.clone(), session.clone(), message_id),
            team: Team::new(editor.clone(), session.clone(), bot.clone()),
            approvals: Approvals::new(client.clone(), editor.clone(), bot.clone(), message_id),
            client,
            editor,
            session,
            bot,
            message_id,
            state: None,
            announced: false,
        }
    }

    pub const fn message_id(&self) -> Uuid {
        self.message_id
    }

    pub async fn run(mut self, cancellation: &CancellationToken) -> Result<StopReason> {
        self.report(State::Running)?;

        let ended = tokio::select! {
            ended = self.follow() => ended,
            () = cancellation.cancelled() => self.stop().await,
        };
        self.approvals.end().await;

        if self.editor.dialect() == Dialect::First {
            return ended;
        }

        let state = match &ended {
            Ok(reason) => State::stopped(*reason),
            Err(error) => State::failed(error.failure()),
        };
        self.team.end(&State::Unknown)?;
        self.editor.update(&self.session, Update::State(state))?;
        ended
    }

    async fn follow(&mut self) -> Result<StopReason> {
        let reply = self.wait_for_reply().await?;

        match reply.status {
            ReplyStatus::Skipped if reply.reason.as_deref() == Some(STOPPED) => Ok(StopReason::Cancelled),
            ReplyStatus::Failed | ReplyStatus::Skipped => {
                let reason = reply.reason.unwrap_or_else(|| "no reason given".to_owned());
                Err(AdapterError::Refused(format!("{} didn't answer: {reason}", self.bot)))
            }
            ReplyStatus::Completed | ReplyStatus::Pending => {
                self.narration.finish(&reply.text.unwrap_or_default())?;
                Ok(StopReason::EndTurn)
            }
        }
    }

    async fn stop(&mut self) -> Result<StopReason> {
        match self.client.stop(&self.bot, self.message_id).await {
            Ok(_) => self.team.end(&State::stopped(StopReason::Cancelled))?,
            Err(error) => {
                warn!(%error, "couldn't stop the bot");
                let warning = format!("Tanuki couldn't stop {}, so it may still finish this.", self.bot);
                self.narration.say(&warning)?;
            }
        }

        Ok(StopReason::Cancelled)
    }

    async fn wait_for_reply(&mut self) -> Result<Reply> {
        let mut failures = 0;

        loop {
            let mut reply = match self.client.read_reply(&self.bot, self.message_id).await {
                Ok(reply) => reply,
                Err(error) if error.is_temporary() && failures < RETRIES => {
                    warn!(%error, "couldn't read the reply, so trying again");
                    failures += 1;
                    sleep(RETRY_INTERVAL).await;
                    continue;
                }
                Err(AdapterError::Unreachable) => return Err(AdapterError::ReplyLost),
                Err(error) => return Err(error),
            };
            failures = 0;

            let interval = interval(&reply);
            self.show(&mut reply)?;

            if reply.status != ReplyStatus::Pending {
                return Ok(reply);
            }

            tokio::select! {
                Some(verdict) = self.approvals.next_verdict() => {
                    if verdict? == Verdict::Unanswered {
                        self.ask_elsewhere(&reply)?;
                    }
                }
                () = sleep(interval) => {}
            }
        }
    }

    fn show(&mut self, reply: &mut Reply) -> Result<()> {
        let mut progress = reply.progress.take().unwrap_or_default();

        if self.editor.dialect() == Dialect::Second {
            self.team.follow(std::mem::take(&mut reply.team_tasks))?;
        }

        if !self.team.is_empty() {
            progress.retain(|entry| !matches!(entry, Entry::Tool { tool, .. } if tool == HAND_OFF));
        }

        self.narration.follow(progress)?;

        self.approvals.withdraw_missing(&reply.approvals);

        if reply.status != ReplyStatus::Pending {
            return Ok(());
        }

        let mut is_blocked = false;

        for approval in &reply.approvals {
            let child = approval.bot.as_deref().and_then(|bot| self.team.session_of(bot));
            is_blocked |= child.is_none();
            self.approvals.ask(child.as_deref().unwrap_or(&self.session), approval.clone());
        }
        self.report(if is_blocked { State::RequiresAction } else { State::Running })?;

        let undecidable = reply.awaiting_approval && reply.approvals.is_empty();

        if undecidable && !self.announced {
            self.ask_elsewhere(reply)?;
        }
        self.announced = undecidable;
        Ok(())
    }

    fn ask_elsewhere(&mut self, reply: &Reply) -> Result<()> {
        let page = reply.approval_page.as_deref().unwrap_or("Tanuki's dashboard");
        self.narration.say(&format!("{} needs your approval to continue: {page}", self.bot))
    }

    fn report(&mut self, state: State) -> Result<()> {
        if self.editor.dialect() == Dialect::First || self.state.as_ref() == Some(&state) {
            return Ok(());
        }

        self.state = Some(state.clone());
        self.editor.update(&self.session, Update::State(state))
    }
}

fn interval(reply: &Reply) -> Duration {
    let is_working =
        |status: TaskStatus, awaiting_approval: bool| status == TaskStatus::Running && !awaiting_approval;
    let others_work = reply.team_tasks.iter().any(|task| is_working(task.status, task.awaiting_approval));

    if reply.awaiting_approval && !others_work { APPROVAL_INTERVAL } else { PROGRESS_INTERVAL }
}
