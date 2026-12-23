use chrono::{DateTime, FixedOffset, NaiveDateTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer, Serializer, de};
use serde_json::{Map, Value};
use tanuki::clock::iso_format;
use tanuki::prelude::*;
use tanuki::schema::parse;
use tanuki::schema::subscription::{
    ConditionValue, SubscriptionCondition, SubscriptionCreate, SubscriptionFilter, SubscriptionInstruction,
    SubscriptionOperator,
};

use crate::errors::ScheduleError;
use crate::events::ScheduleTriggered;
use crate::recurrence::Recurrence;

pub const SCHEDULE_PREFIX: &str = "schedules:";

pub fn bot_prefix(bot_id: Uuid) -> String {
    format!("{SCHEDULE_PREFIX}{bot_id}:")
}

#[schema]
pub struct ScheduleTiming {
    #[serde(default)]
    #[garde(custom(replaces(&self.run_at)))]
    #[schemars(with = "Option<String>", length(max = 128))]
    #[schema(value_type = Option<String>, max_length = 128)]
    pub cron: Option<Recurrence>,
    #[serde(default, deserialize_with = "read_moment")]
    pub run_at: Option<DateTime<FixedOffset>>,
    #[serde(default, deserialize_with = "read_timezone", serialize_with = "write_timezone")]
    #[schemars(with = "String", length(max = 100))]
    #[schema(value_type = String, max_length = 100)]
    pub timezone: Tz,
}

impl ScheduleTiming {
    pub fn from_filter(filter: &SubscriptionFilter) -> Result<Self> {
        let mut values = Map::new();

        for condition in &filter.conditions {
            let (SubscriptionOperator::Equals, Some(ConditionValue::Text(value))) =
                (condition.operator, &condition.value)
            else {
                return Err(ScheduleError::Filter.into());
            };

            if values.insert(condition.field.to_string(), value.clone().into()).is_some() {
                return Err(ScheduleError::Filter.into());
            }
        }

        if filter.in_conversation {
            return Err(ScheduleError::Filter.into());
        }

        parse(Value::Object(values))
    }

    pub fn next_after(&self, after: DateTime<Utc>) -> Result<DateTime<Utc>> {
        match (&self.run_at, &self.cron) {
            (Some(run_at), _) => Ok(run_at.to_utc()),
            (None, Some(cron)) => {
                let next = cron.next_after(after.with_timezone(&self.timezone));
                Ok(next.map_err(ScheduleError::Exhausted)?)
            }
            (None, None) => Err(ScheduleError::Filter.into()),
        }
    }
}

#[schema]
pub struct ScheduleCreate {
    #[serde(default)]
    #[garde(custom(replaces(&self.run_at)))]
    #[schemars(with = "Option<String>", length(max = 128))]
    #[schema(value_type = Option<String>, max_length = 128)]
    pub cron: Option<Recurrence>,
    #[serde(default, deserialize_with = "read_moment")]
    pub run_at: Option<DateTime<FixedOffset>>,
    #[serde(default, deserialize_with = "read_timezone", serialize_with = "write_timezone")]
    #[schemars(with = "String", length(max = 100))]
    #[schema(value_type = String, max_length = 100)]
    pub timezone: Tz,
    pub instruction: SubscriptionInstruction,
    #[serde(default)]
    pub expires_at: Option<DateTime<Utc>>,
}

impl ScheduleCreate {
    pub fn timing(&self) -> ScheduleTiming {
        ScheduleTiming { cron: self.cron.clone(), run_at: self.run_at, timezone: self.timezone }
    }

    pub fn subscription(self) -> SubscriptionCreate {
        let moment = self.run_at.map(|run_at| SubscriptionCondition::equals("run_at", iso_format(&run_at)));
        let recurring = self.cron.map(|cron| SubscriptionCondition::equals("cron", String::from(cron)));
        let timezone = SubscriptionCondition::equals("timezone", self.timezone.name());

        SubscriptionCreate {
            event_type: ScheduleTriggered::NAME.parse().expect("an event name is a valid event type"),
            filter: SubscriptionFilter {
                conditions: moment.or(recurring).into_iter().chain([timezone]).collect(),
                in_conversation: false,
            },
            instruction: Some(self.instruction),
            delivery: TurnDelivery::None,
            expires_at: self.expires_at,
        }
    }
}

#[schema]
pub struct ScheduleDetail {
    #[serde(default)]
    pub verification_pending: bool,
    pub subscription_id: Uuid,
    pub next_run: DateTime<Utc>,
}

#[schema]
pub struct ScheduleRunCreate {
    pub subscription_id: Uuid,
}

#[schema]
pub struct ScheduleRunDetail {
    pub event_id: Uuid,
}

fn replaces(
    run_at: &Option<DateTime<FixedOffset>>,
) -> impl FnOnce(&Option<Recurrence>, &()) -> garde::Result + '_ {
    move |cron, ()| {
        if cron.is_some() == run_at.is_some() {
            return Err(garde::Error::new("Supply either run_at with an offset or a five-field cron"));
        }

        Ok(())
    }
}

fn read_moment<'de, D: Deserializer<'de>>(source: D) -> Result<Option<DateTime<FixedOffset>>, D::Error> {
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

fn read_timezone<'de, D: Deserializer<'de>>(source: D) -> Result<Tz, D::Error> {
    let name = String::deserialize(source)?;
    name.parse().map_err(|_| de::Error::custom("Use an IANA time zone such as Europe/London"))
}

fn write_timezone<S: Serializer>(timezone: &Tz, output: S) -> Result<S::Ok, S::Error> {
    output.serialize_str(timezone.name())
}
