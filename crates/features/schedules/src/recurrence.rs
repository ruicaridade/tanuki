use std::fmt;
use std::ops::RangeInclusive;
use std::str::FromStr;

use chrono::{DateTime, LocalResult, TimeZone, Utc};
use chrono_tz::Tz;
use croner::Cron;
use croner::errors::CronError;
use croner::parser::{CronParser, Seconds, Year};
use serde::{Deserialize, Serialize};
use tanuki::clock::utc_now;

const MAX_LENGTH: usize = 128;
const FIXED: &str = "Use a fixed five-field cron expression such as '0 8 * * *'";
const INVALID: &str = "Use a valid five-field cron expression";
const MONTHS: [&str; 12] =
    ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Recurrence {
    text: String,
    crons: Vec<Cron>,
}

impl Recurrence {
    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn expressions(&self) -> impl Iterator<Item = String> {
        self.crons.iter().map(|cron| format!("0 {}", cron.as_str()))
    }

    pub fn next_after(&self, after: DateTime<Tz>) -> Result<DateTime<Utc>, CronError> {
        let upcoming = self.crons.iter().map(|cron| {
            let mut next = cron.find_next_occurrence(&after, false)?;

            while is_repeated(next) {
                next = cron.find_next_occurrence(&next, false)?;
            }

            Ok(next.to_utc())
        });
        let upcoming = upcoming.collect::<Result<Vec<_>, _>>()?;

        upcoming.into_iter().min().ok_or(CronError::TimeSearchLimitExceeded)
    }
}

impl FromStr for Recurrence {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if text.chars().count() > MAX_LENGTH {
            return Err(format!("expected at most {MAX_LENGTH} characters"));
        }

        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            return Err(FIXED.to_owned());
        };
        let (minute, hour) = (spell_out(minute, 0..=59, &[]), spell_out(hour, 0..=23, &[]));
        let (day, month) = (spell_out(day, 1..=31, &[]), spell_out(month, 1..=12, &MONTHS));
        let weekday = spell_out(weekday, 0..=6, &WEEKDAYS);

        let days = match (is_any(&day), is_any(&weekday)) {
            (false, false) => vec![(day.as_str(), "*"), ("*", weekday.as_str())],
            _ => vec![(day.as_str(), weekday.as_str())],
        };
        let crons = days.into_iter().map(|(day, weekday)| {
            let cron = CronParser::builder()
                .seconds(Seconds::Disallowed)
                .year(Year::Disallowed)
                .build()
                .parse(&format!("{minute} {hour} {day} {month} {weekday}"))?;

            cron.find_next_occurrence(&utc_now(), false)?;
            Ok::<_, CronError>(cron)
        });

        match crons.collect() {
            Ok(crons) => Ok(Self { text: text.to_owned(), crons }),
            Err(_) => Err(INVALID.to_owned()),
        }
    }
}

impl TryFrom<String> for Recurrence {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl From<Recurrence> for String {
    fn from(recurrence: Recurrence) -> Self {
        recurrence.text
    }
}

impl fmt::Display for Recurrence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.text)
    }
}

pub fn is_repeated(moment: DateTime<Tz>) -> bool {
    match moment.timezone().from_local_datetime(&moment.naive_local()) {
        LocalResult::Ambiguous(_, later) => later == moment,
        _ => false,
    }
}

fn is_any(field: &str) -> bool {
    matches!(field, "*" | "?")
}

fn spell_out(field: &str, range: RangeInclusive<u32>, names: &[&str]) -> String {
    let parts: Vec<&str> = field.split(',').collect();

    if parts.contains(&"*") {
        return "*".to_owned();
    }

    parts.into_iter().map(|part| spell_out_part(part, &range, names)).collect::<Vec<_>>().join(",")
}

fn spell_out_part(part: &str, range: &RangeInclusive<u32>, names: &[&str]) -> String {
    let (first, last) = (*range.start(), *range.end());
    let number = |text: &str| {
        let named = names.iter().position(|name| name.eq_ignore_ascii_case(text));
        named.map(|index| index as u32 + first).or_else(|| text.parse().ok())
    };
    let (span, step) = part.split_once('/').map_or((part, None), |(span, step)| (span, Some(step)));

    if let (Some(start), Some(step)) = (number(span), step) {
        return format!("{start}-{last}/{step}");
    }

    if let Some(weekday) = part.strip_prefix(['L', 'l']).filter(|weekday| !weekday.is_empty()) {
        return format!("{weekday}L");
    }

    let wrapped = span.split_once('-').and_then(|(from, to)| Some((number(from)?, number(to)?)));
    let step = step.map_or(Some(1), |step| step.parse().ok().filter(|step| *step > 0));

    match (wrapped, step) {
        (Some((from, to)), Some(step)) if from > to && range.contains(&from) && range.contains(&to) => {
            let size = last - first + 1;
            let values = (from..=to + size).step_by(step);
            values.map(|value| ((value - first) % size + first).to_string()).collect::<Vec<_>>().join(",")
        }
        _ => part.to_owned(),
    }
}
