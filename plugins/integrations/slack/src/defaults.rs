use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::events::{Event, SlackMessageReceived};

pub const TEAM_FIELD: &str = "team_id";
pub const CHANNEL_FIELD: &str = "channel_id";
const EQUALS: &str = "equals";

#[derive(Deserialize)]
pub struct Subscription {
    pub bot_id: Uuid,
    pub filter: Filter,
}

#[derive(Deserialize)]
pub struct Filter {
    #[serde(default)]
    conditions: Vec<Condition>,
}

#[derive(Deserialize)]
struct Condition {
    field: String,
    operator: String,
    value: Option<Value>,
}

impl Filter {
    pub fn equal(&self, field: &str) -> Option<&str> {
        let conditions = self.conditions.iter().rev();
        let mut equal = conditions.filter(|known| known.operator == EQUALS && known.field == field);
        equal.find_map(|condition| condition.value.as_ref()?.as_str())
    }
}

pub fn default_subscriptions(team_id: &str, bot_user_id: &str) -> [Value; 3] {
    let team = json!({ "field": TEAM_FIELD, "operator": EQUALS, "value": team_id });
    let from_people = json!({ "field": "author_is_bot", "operator": EQUALS, "value": false });
    let mentions = json!({ "field": "mentioned_user_ids", "operator": "contains", "value": bot_user_id });
    let direct = json!({ "field": "direct_to_user_id", "operator": EQUALS, "value": bot_user_id });
    let replies = json!({ "field": "is_thread_reply", "operator": EQUALS, "value": true });

    [
        subscription(json!([team, mentions]), false),
        subscription(json!([team, from_people, direct]), false),
        subscription(json!([team, from_people, replies]), true),
    ]
}

fn subscription(conditions: Value, in_conversation: bool) -> Value {
    json!({
        "event_type": SlackMessageReceived::NAME,
        "filter": { "conditions": conditions, "in_conversation": in_conversation },
        "instruction": null,
        "delivery": "origin",
        "expires_at": null,
    })
}
