use std::fmt::Display;

use chrono::{DateTime, SecondsFormat, SubsecRound, TimeZone, Utc};

pub fn utc_now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(6)
}

pub fn iso_format<Zone: TimeZone>(moment: &DateTime<Zone>) -> String
where
    Zone::Offset: Display,
{
    let precision =
        if moment.timestamp_subsec_micros() == 0 { SecondsFormat::Secs } else { SecondsFormat::Micros };
    moment.to_rfc3339_opts(precision, false)
}
