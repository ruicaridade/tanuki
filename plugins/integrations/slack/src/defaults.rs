use tanuki::events::TurnDelivery;
use tanuki::prelude::*;
use tanuki::schema::subscription::{
    SubscriptionCondition, SubscriptionCreate, SubscriptionFilter, SubscriptionOperator,
};

use crate::events::SlackMessageReceived;

pub const TEAM_FIELD: &str = "team_id";
pub const CHANNEL_FIELD: &str = "channel_id";

pub fn default_subscriptions(team_id: &str, bot_user_id: &str) -> [SubscriptionCreate; 3] {
    let team = SubscriptionCondition::equals(TEAM_FIELD, team_id);
    let from_people = SubscriptionCondition::equals("author_is_bot", false);
    let mentions = SubscriptionCondition {
        operator: SubscriptionOperator::Contains,
        ..SubscriptionCondition::equals("mentioned_user_ids", bot_user_id)
    };
    let direct = SubscriptionCondition::equals("direct_to_user_id", bot_user_id);
    let replies = SubscriptionCondition::equals("is_thread_reply", true);

    [
        subscription(vec![team.clone(), mentions], false),
        subscription(vec![team.clone(), from_people.clone(), direct], false),
        subscription(vec![team, from_people, replies], true),
    ]
}

fn subscription(conditions: Vec<SubscriptionCondition>, in_conversation: bool) -> SubscriptionCreate {
    SubscriptionCreate {
        event_type: SlackMessageReceived::NAME.parse().expect("an event name fits"),
        filter: SubscriptionFilter { conditions, in_conversation },
        instruction: None,
        delivery: TurnDelivery::Origin,
        expires_at: None,
    }
}
