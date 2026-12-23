use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki_schedules::events::ScheduleTriggered;
use tanuki_schedules::schema::ScheduleTiming;
use tanuki_workflows::revisions::SavedWorkflow;

fn timing(workflow: &SavedWorkflow) -> Result<Option<ScheduleTiming>> {
    if workflow.event_type != ScheduleTriggered::NAME {
        return Ok(None);
    }

    ScheduleTiming::from_filter(&workflow.filter).map(Some)
}

pub fn recurs(workflow: &SavedWorkflow) -> Result<bool> {
    Ok(timing(workflow)?.is_some_and(|timing| timing.cron.is_some()))
}

pub fn runs_again(workflow: &SavedWorkflow, now: DateTime<Utc>) -> Result<bool> {
    let Some(timing) = timing(workflow)? else {
        return Ok(true);
    };

    if timing.cron.is_none() {
        return Ok(false);
    }

    match workflow.expires_at {
        Some(expires_at) => Ok(timing.next_after(now)? < expires_at),
        None => Ok(true),
    }
}
