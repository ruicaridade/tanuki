use tanuki::prelude::*;

use crate::events::{ImessageRequested, Place};
use crate::schema::{ImessageCreate, ImessageQueued};

#[derive(Default)]
pub struct ImessageTool;

#[tools("imessage", external_write = false)]
impl ImessageTool {
    #[tool(
        "Send an iMessage in a chat you're in. Your reply already goes where the message you're answering \
        came from, so use this only from a schedule or to write somewhere else. A person has to write to \
        you first."
    )]
    async fn send_imessage(&self, context: &ToolContext, draft: ImessageCreate) -> Result<ImessageQueued> {
        let ImessageCreate { space_id, line_id, text } = draft;
        let place = Place {
            bot_id: context.bot.id,
            space_id: space_id.as_str().to_owned(),
            line_id: line_id.into_inner(),
        };

        context.events.emit(ImessageRequested { place, text: text.into_inner() }).await?;
        Ok(ImessageQueued { space_id })
    }
}
