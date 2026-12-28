use tanuki::plugin::PluginRegistry;
use tanuki::prelude::*;
use tanuki::protocol::{ConversationAnswer, EventQuestion};

use crate::hosted::access::Grant;
use crate::hosted::events::{HostedEvent, describe, with_conversation};
use crate::hosted::host::QUESTION_LIMIT;
use crate::hosted::plugin::HostedPlugin;

pub async fn recall(plugins: &PluginRegistry, db: &Db, event: Occurrence) -> Result<Occurrence> {
    let is_known = event.on::<HostedEvent>().is_none_or(|hosted| hosted.conversation().is_some());

    if is_known || event.on::<dyn Conversational>().is_none() {
        return Ok(event);
    }

    let owner = plugins.owner(event.name()).and_then(|owner| plugins.find(owner));
    let Some(plugin) = owner.and_then(HostedPlugin::of) else {
        return Ok(event);
    };

    db.release().await?;
    let question = EventQuestion {
        event: describe(&event)?,
        bot: None,
        core: plugin.program.core(QUESTION_LIMIT, Grant::default())?,
    };
    let answer: Option<ConversationAnswer> =
        plugin.program.ask("conversation", &question, QUESTION_LIMIT).await?;

    match answer.and_then(|answer| answer.conversation) {
        Some(conversation) => with_conversation(event, conversation),
        None => Ok(event),
    }
}
