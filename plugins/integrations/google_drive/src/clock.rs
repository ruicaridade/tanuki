use chrono::{DateTime, SubsecRound, Utc};

pub fn utc_now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(6)
}
