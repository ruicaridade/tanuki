use serde::Deserialize;
use serde_json::Value;
use tanuki_plugin::protocol::{ConnectionAssignment, PluginBot, SubscriptionCheck};
use tanuki_plugin::{Core, Refusal, Result, parse};

use crate::connection::{SentryBotSettings, SentryConnectionSettings, SentryWebhook};
use crate::events::REGRESSED;

const UNCONFIGURED: &str = "Configure the Sentry regression webhook and connect this bot.";
const OTHER_SERVER: &str = "The webhook and connection must use the same Sentry server and organization.";

#[derive(Deserialize)]
struct Subscription {
    event_type: String,
    filter: Filter,
}

#[derive(Deserialize)]
struct Filter {
    #[serde(default)]
    conditions: Vec<Condition>,
}

#[derive(Deserialize)]
struct Condition {
    field: String,
    operator: Operator,
    #[serde(default)]
    value: Value,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Operator {
    Equals,
    NotEquals,
    Contains,
}

pub async fn refuses(webhook: Option<&SentryWebhook>, check: SubscriptionCheck) -> Result<Option<String>> {
    let subscription: Subscription =
        serde_json::from_value(Value::Object(check.subscription)).map_err(Refusal::refused)?;
    let Some(webhook) = webhook.filter(|_| subscription.event_type == REGRESSED) else {
        return Ok(Some(UNCONFIGURED.to_owned()));
    };

    let assignments = Core::from(check.core).list_assignments().await?;
    let assigned = assignments.into_iter().find(|assigned| assigned.binding.bot_id == check.bot.id);
    let Some(ConnectionAssignment { settings, bot_settings, .. }) = assigned else {
        return Ok(Some(UNCONFIGURED.to_owned()));
    };
    let settings: SentryConnectionSettings = parse(Value::Object(settings))?;
    let bot_settings: SentryBotSettings = parse(Value::Object(bot_settings))?;

    if !webhook.serves(&settings) {
        return Ok(Some(OTHER_SERVER.to_owned()));
    }

    let mut conditions = subscription.filter.conditions.iter();
    let refusal = conditions.find_map(|condition| mismatch(condition, &settings, &bot_settings, &check.bot));
    Ok(refusal.map(str::to_owned))
}

fn mismatch(
    condition: &Condition,
    settings: &SentryConnectionSettings,
    bot_settings: &SentryBotSettings,
    bot: &PluginBot,
) -> Option<&'static str> {
    let value = condition.value.as_str().unwrap_or_default();

    if condition.operator != Operator::Equals {
        return None;
    }

    match condition.field.as_str() {
        "organization" if *value != *settings.organization => {
            Some("Choose the connected Sentry organization.")
        }
        "project" if !bot_settings.allows(value) => Some("Choose a project available to this bot."),
        "bot_id" if value != bot.id.to_string() => {
            Some("Sentry regression events belong to the connected bot.")
        }
        _ => None,
    }
}
