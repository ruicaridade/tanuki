mod bucket;
mod errors;
mod settings;

use tanuki::clock::utc_now;
use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::settings::from_env;

pub use crate::bucket::ArchiveBucket;
pub use crate::errors::ArchiveError;
pub use crate::settings::ArchiveSettings;

const NAME: &str = "archive";
const HOURLY: &str = "0 0 * * * *";

#[plugin]
pub struct Archive {
    bucket: String,
    settings: ArchiveSettings,
}

impl Archive {
    pub fn new(bucket: impl Into<String>) -> Result<Self> {
        Ok(Self::with_settings(bucket, from_env("TANUKI_ARCHIVE_")?))
    }

    pub fn with_settings(bucket: impl Into<String>, settings: ArchiveSettings) -> Self {
        Self { bucket: bucket.into(), settings }
    }
}

impl Owner for Archive {
    fn name(&self) -> &str {
        NAME
    }
}

#[async_trait]
impl Plugin for Archive {
    fn schedules(&self) -> Vec<Schedule> {
        vec![Schedule::new(NAME, HOURLY)]
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        let bucket = ArchiveBucket::connect(&self.bucket, &self.settings).await;

        starting.supply(Arc::new(bucket));
        Ok(())
    }
}

#[hooks]
impl Archive {
    #[hook(when = |schedule| schedule.name == NAME, partition = |_| NAME.to_owned())]
    async fn archive_events(
        &self,
        _schedule: On<ScheduleFired>,
        bucket: Dep<ArchiveBucket>,
        events: EventSink,
        db: Db,
    ) -> Result {
        let log = events.log();
        let before = utc_now() - self.settings.retention();

        for _ in 0..self.settings.batches {
            let archivable = log.take_archivable(&db, before, self.settings.batch_size.into()).await?;

            if archivable.is_empty() {
                break;
            }

            bucket.store(&archivable).await?;
            log.forget(&db, &archivable.iter().map(|event| event.id).collect::<Vec<_>>()).await?;
        }

        Ok(())
    }
}
