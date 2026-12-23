use tanuki::prelude::*;

#[derive(Debug, thiserror::Error, Failure)]
pub enum ScheduleError {
    #[error("no subscription {id} belongs to you")]
    #[failure(status = NOT_FOUND, name = "SubscriptionNotFoundError")]
    NotFound { id: Uuid },
    #[error("Use a run_at or cron equality and optionally one timezone equality")]
    #[failure(permanent, name = "ScheduleFilterError")]
    Filter,
    #[error("the schedule has no next run: {0}")]
    #[failure(permanent, name = "ScheduleExhaustedError")]
    Exhausted(#[from] croner::errors::CronError),
}
