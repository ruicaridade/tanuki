use chrono::TimeDelta;
use dbos::sysdb::types::Timestamp;
use dbos::{Children, Client, WorkflowFilter, WorkflowState};
use tanuki::clock::utc_now;
use tanuki::hooks::{Owner, Schedule};
use tanuki::prelude::*;

use crate::engine::store::unexpected;
use crate::queries::{activity, control, event as records, message_file as files, task as tasks};

const NAME: &str = "tanuki.retention";
const HOURLY: &str = "0 30 * * * *";

const FINISHED_WORKFLOWS: TimeDelta = TimeDelta::days(7);
const RECORDS: TimeDelta = TimeDelta::days(90);
const MESSAGE_FILES: TimeDelta = TimeDelta::days(7);
const CHARGES: TimeDelta = TimeDelta::days(1);

const BATCH: i64 = 500;
const BATCHES: usize = 40;

pub struct RetentionHooks;

impl Owner for RetentionHooks {
    fn name(&self) -> &str {
        "retention"
    }
}

impl RetentionHooks {
    pub fn schedule() -> Schedule {
        Schedule::new(NAME, HOURLY)
    }
}

#[hooks]
impl RetentionHooks {
    #[hook(when = |schedule| schedule.name == NAME, partition = |_| NAME.to_owned())]
    async fn prune_workflows(&self, _schedule: On<ScheduleFired>, client: Dep<Client>) -> Result {
        let before = (utc_now() - FINISHED_WORKFLOWS).timestamp_millis();
        let finished = WorkflowFilter {
            status: vec![WorkflowState::Success, WorkflowState::Error, WorkflowState::Cancelled],
            completed_before: Some(Timestamp::from_epoch_ms(before)),
            limit: Some(BATCH),
            load_input: false,
            load_output: false,
            ..WorkflowFilter::default()
        };

        for _ in 0..BATCHES {
            let found = client.list_workflows(&finished).await.map_err(unexpected)?;

            if found.is_empty() {
                break;
            }

            let ids: Vec<_> = found.iter().map(|workflow| workflow.workflow_id.as_str()).collect();
            client.delete_all(&ids, Children::Skip).await.map_err(unexpected)?;
        }

        Ok(())
    }

    #[hook(when = |schedule| schedule.name == NAME, partition = |_| NAME.to_owned())]
    async fn prune_records(&self, _schedule: On<ScheduleFired>, db: Db) -> Result {
        let now = utc_now();
        control::delete_charges(&db, now - CHARGES).await?;

        files::delete_lost_message_files(&db, now - MESSAGE_FILES).await?;

        let before = now - RECORDS;
        activity::delete_turn_activities(&db, before).await?;
        tasks::delete_finished_batches(&db, before).await?;
        records::delete_abandoned_failures(&db, before).await?;
        records::delete_spent_event_keys(&db, before).await
    }
}
