use std::collections::HashSet;

use dbos::{Client, ScheduleFilter, ScheduleSpec};
use tanuki::hooks::{HookError, Schedule};
use tanuki::services::Scheduler;
use tanuki::{Result, async_trait};

use crate::engine::FIRE;
use crate::engine::store::unexpected;

pub struct CronScheduler {
    client: Client,
}

impl CronScheduler {
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

#[async_trait]
impl Scheduler for CronScheduler {
    async fn reconcile(&self, schedules: &[Schedule], prefix: Option<&str>) -> Result {
        let names: HashSet<_> = schedules.iter().map(|schedule| schedule.name.as_str()).collect();
        let prefix = prefix.unwrap_or_default();

        if names.len() != schedules.len() {
            return Err(HookError::Registration("two schedules have the same name".to_owned()).into());
        }

        if names.iter().any(|name| !name.starts_with(prefix)) {
            return Err(HookError::Registration(format!("a schedule is outside {prefix:?}")).into());
        }

        let filter = ScheduleFilter { workflow_names: vec![FIRE], ..ScheduleFilter::default() };
        let existing = self.client.list_schedules(&filter).await.map_err(unexpected)?;
        let wanted = schedules.iter().map(spec).collect::<Result<Vec<_>, _>>().map_err(unexpected)?;
        self.client.apply_schedules(&wanted).await.map_err(unexpected)?;

        for schedule in existing {
            let name = schedule.schedule_name();

            if name.starts_with(prefix) && !names.contains(name) {
                self.remove(name).await?;
            }
        }

        Ok(())
    }

    async fn remove(&self, name: &str) -> Result {
        Ok(self.client.delete_schedule(name).await.map_err(unexpected)?)
    }
}

fn spec(schedule: &Schedule) -> dbos::Result<ScheduleSpec> {
    let mut spec = ScheduleSpec::for_workflow(&schedule.name, FIRE, &schedule.cron, &schedule.name)?;
    spec.cron_timezone = schedule.timezone.clone();
    Ok(spec)
}
