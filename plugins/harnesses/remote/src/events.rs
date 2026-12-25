use tanuki::events::BotEvent;
use tanuki::prelude::*;

#[event("remote.account.updated", is(BotEvent), trigger_fields(runtime, signed_in), activity)]
pub struct AccountUpdated {
    pub bot_id: Uuid,
    pub runtime: String,
    pub signed_in: bool,
}
