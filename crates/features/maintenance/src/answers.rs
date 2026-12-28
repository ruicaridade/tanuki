use rust_decimal::Decimal;
use tanuki::prelude::*;
use tanuki::protocol::TurnUsage;

pub const REVIEW_CONVERSATION: &str = "review:";
pub const AUDIT_CONVERSATION: &str = "audit:";
const ORIGINS: [&str; 2] = ["maintenance", "workflows"];

pub struct Answer {
    pub reply: Result<String, String>,
    pub cost: Option<Decimal>,
}

impl Answer {
    pub fn read(event: &On<dyn TurnEvent>) -> Option<Self> {
        let cost = |usage: &Option<TurnUsage>| usage.as_ref().and_then(|usage| usage.cost_usd);

        Some(match TurnOutcome::read(event.occurrence())? {
            TurnOutcome::Completed(turn) => Self { reply: Ok(turn.text.clone()), cost: cost(&turn.usage) },
            TurnOutcome::Failed(turn) => Self { reply: Err(turn.reason.clone()), cost: cost(&turn.usage) },
            TurnOutcome::Skipped(turn) => Self { reply: Err(turn.reason.to_string()), cost: None },
        })
    }
}

pub fn answers(event: &On<dyn TurnEvent>, conversation: &str) -> bool {
    let turn = event.turn();
    let asked = turn.origin_plugin.as_deref().is_some_and(|plugin| ORIGINS.contains(&plugin));

    asked
        && turn.conversation_key.starts_with(conversation)
        && TURN_OUTCOMES.contains(&event.occurrence().name())
}
