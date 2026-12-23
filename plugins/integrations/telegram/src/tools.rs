use tanuki::prelude::*;

use crate::errors::TelegramError;
use crate::events::{Place, TelegramMessageRequested};
use crate::schema::{TelegramMessageCreate, TelegramMessageQueued};

#[derive(Default)]
pub struct TelegramTool;

#[tools("telegram", external_write = false)]
impl TelegramTool {
    #[tool(
        "Send a message to a Telegram chat you're in. Your reply already goes where the message you're \
        answering came from, so use this only from a schedule or to write somewhere else. A person has to \
        write to you first."
    )]
    async fn send_telegram_message(
        &self,
        context: &ToolContext,
        draft: TelegramMessageCreate,
    ) -> Result<TelegramMessageQueued> {
        let TelegramMessageCreate { chat_id, topic_id, text } = draft;
        let place = Place {
            bot_id: context.bot.id,
            chat_id: chat_id.as_str().parse().map_err(|_| TelegramError::Event)?,
            topic_id,
        };

        context.events.emit(TelegramMessageRequested { place, text: text.into_inner() }).await?;
        Ok(TelegramMessageQueued { chat_id, topic_id })
    }
}
