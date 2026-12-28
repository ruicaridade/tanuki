use chrono::TimeDelta;
use garde::Validate;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct ArchiveSettings {
    pub bucket: String,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub endpoint_url: Option<String>,
    #[serde(default = "ArchiveSettings::after_days")]
    #[garde(range(min = 1))]
    pub after_days: u32,
    #[serde(default = "ArchiveSettings::batch_size")]
    #[garde(range(min = 1))]
    pub batch_size: u32,
    #[serde(default = "ArchiveSettings::batches")]
    #[garde(range(min = 1))]
    pub batches: u32,
}

impl ArchiveSettings {
    pub fn retention(&self) -> TimeDelta {
        TimeDelta::days(self.after_days.into())
    }

    fn after_days() -> u32 {
        30
    }

    fn batch_size() -> u32 {
        500
    }

    fn batches() -> u32 {
        20
    }
}
