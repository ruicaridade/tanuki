use std::num::NonZeroU32;

use rust_decimal::Decimal;
use tanuki::Result;
use tanuki::db::Db;
use tanuki::settings::Settings;

use crate::queries::settings::{self as queries, StoredLimits};

const BOTS_PER_PERSON: u32 = 20;
const DEFAULT_HOURLY_REQUESTS: NonZeroU32 = NonZeroU32::new(1000).expect("1000 is not zero");
const DEFAULT_DAILY_USD: Decimal = Decimal::from_parts(50, 0, 0, false, 0);

pub struct Limits {
    pub bots_per_person: u32,
    pub default_hourly_requests: NonZeroU32,
    pub default_daily_usd: Decimal,
    pub daily_usd: Option<Decimal>,
}

impl Limits {
    pub async fn read(db: &Db, settings: &Settings) -> Result<Self> {
        Ok(Self::new(settings, &queries::get_limits(db).await?))
    }

    fn new(settings: &Settings, stored: &StoredLimits) -> Self {
        let whole = |stored: Option<i32>| stored.and_then(|stored| u32::try_from(stored).ok());

        Self {
            bots_per_person: settings
                .bots_per_person
                .or_else(|| whole(stored.bots_per_person))
                .unwrap_or(BOTS_PER_PERSON),
            default_hourly_requests: settings
                .default_hourly_requests
                .or_else(|| whole(stored.default_hourly_requests).and_then(NonZeroU32::new))
                .unwrap_or(DEFAULT_HOURLY_REQUESTS),
            default_daily_usd: settings
                .default_daily_usd
                .or(stored.default_daily_usd)
                .unwrap_or(DEFAULT_DAILY_USD),
            daily_usd: settings.daily_usd.or(stored.daily_usd),
        }
    }
}
