use std::time::Duration;

use tanuki::checkpoints::Journal;
use tanuki::plugin::ComputerUse;
use tanuki::prelude::*;
use tanuki::protocol::{ComputerReadiness, JobKind, JobStart, JobState, JobStatus};
use tanuki::services::{Computer, WorkspaceError};
use tokio::time::{Instant, sleep};

use crate::events::{LoginChanged, LoginRequested};
use crate::fleet::Fleet;
use crate::line::Line;
use crate::models::LoginAgent;
use crate::open::OpenComputer;
use crate::queries;

const WAKE_LIMIT: Duration = Duration::from_secs(600);
const WAKE_PAUSE: Duration = Duration::from_secs(1);
const SIGN_IN_SECONDS: u32 = 900;

pub async fn sign_in_to_codex(
    request: &On<LoginRequested>,
    context: &HookContext,
    open: &OpenComputer,
    fleet: &Fleet,
) -> Result {
    let (db, journal) = (context.db(), context.checkpoints()?);
    let job = request.id();
    let signed_in = attempt(db, journal, job, open, fleet).await?;

    let current = queries::find_login(db, request.bot_id, LoginAgent::Codex).await?;
    if current.is_none_or(|login| login.job_id != Some(job)) {
        return Ok(());
    }

    if signed_in {
        queries::save_login(db, request.bot_id, LoginAgent::Codex, None, None).await?;
    } else {
        queries::delete_login(db, request.bot_id, LoginAgent::Codex).await?;
    }

    let changed = LoginChanged {
        bot_id: request.bot_id,
        user_id: request.user_id,
        agent: LoginAgent::Codex,
        signed_in,
    };
    context.events.emit(changed).await?;
    Ok(())
}

async fn attempt(db: &Db, journal: &Journal, job: Uuid, open: &OpenComputer, fleet: &Fleet) -> Result<bool> {
    if !journal.rest(wait_awake(open)).await? {
        return Ok(false);
    }

    let line = line(db, open.wanted, fleet).await?;
    let start = JobStart {
        arguments: ["codex", "login", "--device-auth"].map(str::to_owned).into(),
        kind: JobKind::Background,
        limit_seconds: Some(SIGN_IN_SECONDS),
        ..JobStart::default()
    };

    let status = journal.rest(async {
        let mut status = line.start(job, &start).await?;
        while status.is_running() {
            open.wake().await?;
            status = line.read(job, status.size, true).await?.0;
        }
        Ok(status)
    });
    let status: JobStatus = status.await?;
    Ok(status.state == JobState::Exited { code: 0 })
}

async fn wait_awake(open: &OpenComputer) -> Result<bool> {
    let deadline = Instant::now() + WAKE_LIMIT;

    while Instant::now() < deadline {
        match open.wake().await? {
            ComputerReadiness::Ready => return Ok(true),
            ComputerReadiness::Refused { .. } => return Ok(false),
            ComputerReadiness::Starting | ComputerReadiness::Waiting => sleep(WAKE_PAUSE).await,
        }
    }

    Ok(false)
}

async fn line(db: &Db, wanted: ComputerUse, fleet: &Fleet) -> Result<Line> {
    let computer = queries::find_computer(db, wanted.bot_id).await?.ok_or(WorkspaceError::Asleep)?;
    fleet.line(&computer).await
}
