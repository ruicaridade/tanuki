use chrono::TimeDelta;
use garde::Validate;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, Validate)]
#[serde(default)]
#[garde(allow_unvalidated)]
pub struct ArchiveSettings {
    pub region: Option<String>,
    pub endpoint_url: Option<String>,
    #[garde(range(min = 1))]
    pub after_days: u32,
    #[garde(range(min = 1))]
    pub batch_size: u32,
    #[garde(range(min = 1))]
    pub batches: u32,
}

impl ArchiveSettings {
    pub fn retention(&self) -> TimeDelta {
        TimeDelta::days(self.after_days.into())
    }
}

impl Default for ArchiveSettings {
    fn default() -> Self {
        Self { region: None, endpoint_url: None, after_days: 30, batch_size: 500, batches: 20 }
    }
}
