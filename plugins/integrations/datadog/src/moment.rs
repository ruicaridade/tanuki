use std::fmt::{Display, Formatter};
use std::str::FromStr;
use std::sync::LazyLock;

use chrono::{DateTime, Datelike, TimeDelta, Utc};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tanuki::clock::utc_now;
use utoipa::openapi::{RefOr, Schema};
use utoipa::{PartialSchema, ToSchema};

const EXPECTED: &str = "'now', 'now-<n><s|m|h|d|w>' such as 'now-15m', or an ISO 8601 time";

static AGO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^now-(\d{1,6})([smhdw])$").expect("a valid pattern"));

#[derive(Clone, Copy, Debug, PartialEq, strum::Display, strum::EnumString)]
pub enum Unit {
    #[strum(serialize = "s")]
    Seconds,
    #[strum(serialize = "m")]
    Minutes,
    #[strum(serialize = "h")]
    Hours,
    #[strum(serialize = "d")]
    Days,
    #[strum(serialize = "w")]
    Weeks,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
#[schemars(inline, description = EXPECTED)]
pub enum Moment {
    Now,
    Ago(u32, Unit),
    At(DateTime<Utc>),
}

impl Moment {
    pub fn resolve(self) -> DateTime<Utc> {
        match self {
            Self::Now => utc_now(),
            Self::Ago(amount, unit) => utc_now() - unit.times(amount),
            Self::At(time) => time,
        }
    }
}

impl Unit {
    fn times(self, amount: u32) -> TimeDelta {
        let amount = amount.into();

        match self {
            Self::Seconds => TimeDelta::seconds(amount),
            Self::Minutes => TimeDelta::minutes(amount),
            Self::Hours => TimeDelta::hours(amount),
            Self::Days => TimeDelta::days(amount),
            Self::Weeks => TimeDelta::weeks(amount),
        }
    }
}

impl FromStr for Moment {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let moment = match text {
            "now" => Some(Self::Now),
            _ => relative(text).or_else(|| absolute(text).map(Self::At)),
        };
        let moment = moment.ok_or_else(|| format!("use {EXPECTED}"))?;

        if moment.resolve().year() < 1 {
            return Err("that time reaches too far back".to_owned());
        }

        Ok(moment)
    }
}

impl TryFrom<String> for Moment {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl Display for Moment {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Now => formatter.write_str("now"),
            Self::Ago(amount, unit) => write!(formatter, "now-{amount}{unit}"),
            Self::At(time) => formatter.write_str(&time.to_rfc3339()),
        }
    }
}

impl From<Moment> for String {
    fn from(moment: Moment) -> Self {
        moment.to_string()
    }
}

impl PartialSchema for Moment {
    fn schema() -> RefOr<Schema> {
        String::schema()
    }
}

impl ToSchema for Moment {}

fn relative(text: &str) -> Option<Moment> {
    let (_, [amount, unit]) = AGO.captures(text)?.extract();
    Some(Moment::Ago(amount.parse().ok()?, unit.parse().ok()?))
}

fn absolute(text: &str) -> Option<DateTime<Utc>> {
    let zoned = text.parse::<Timestamp>();
    let time = zoned.or_else(|_| TimeZone::UTC.to_timestamp(text.parse()?)).ok()?;

    DateTime::from_timestamp_micros(time.as_microsecond())
}
