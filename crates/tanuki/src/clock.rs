use std::fmt::Display;

use chrono::{DateTime, FixedOffset, NaiveDateTime, SecondsFormat, SubsecRound, TimeZone, Utc};
use serde::{Deserialize, Deserializer, de};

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

pub fn read_moment<'de, D: Deserializer<'de>>(source: D) -> Result<Option<DateTime<FixedOffset>>, D::Error> {
    let Some(text) = Option::<String>::deserialize(source)? else {
        return Ok(None);
    };
    let to_the_minute = || DateTime::parse_from_str(&text, "%Y-%m-%dT%H:%M%#z");

    text.parse().or_else(|_| to_the_minute()).map(Some).map_err(|_| {
        de::Error::custom(match text.parse::<NaiveDateTime>() {
            Ok(_) => "Input should have timezone info",
            Err(_) => "Input should be a valid datetime",
        })
    })
}
