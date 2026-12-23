use async_trait::async_trait;
use tanuki::Result;
use tanuki::event::{Event, EventSink};
use tanuki::events::{ApiMessageReceived, BotTurnRequested, Turn, TurnDelivery, TurnOutcome};
use tanuki::memory::private_memory_actor;
use tanuki::models::{Bot, User};
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail, BotMessageStatus};
use tanuki::scope::{Dep, Service};
use tanuki::services::{BotConversation, TurnHistory};
use uuid::Uuid;

use crate::services::SessionError;

pub const API_MEMORY: &str = "api";

#[derive(Service)]
#[service(dyn BotConversation)]
pub struct BotMessageService {
    events: EventSink,
    history: Dep<dyn TurnHistory>,
}

#[async_trait]
impl BotConversation for BotMessageService {
    async fn send_message(
        &self,
        bot: &Bot,
        message: BotMessageCreate,
        user: &User,
    ) -> Result<BotMessageDetail> {
        let session_id = message.session_id.map_or_else(
            || format!("tanuki-{}", Uuid::now_v7().simple()),
            |session_id| session_id.to_string(),
        );
        let message = ApiMessageReceived {
            user_id: user.id,
            bot_id: bot.id,
            session_id: session_id.clone(),
            text: message.text.to_string(),
        };
        let conversation_key = message.conversation_key();
        let received = self.events.emit(message).await?;

        let actor_id = user.actor_id();
        let requested = BotTurnRequested {
            turn: Turn {
                bot_id: bot.id,
                origin_event_id: received.id,
                origin_plugin: None,
                conversation_key,
                delivery: TurnDelivery::Origin,
                initiator_user_id: Some(user.id),
            },
            background: false,
            isolated: false,
            subscription_id: None,
            memory_actor_id: private_memory_actor(&[API_MEMORY, &actor_id]),
            actor_id,
            instruction: None,
        };
        self.events.emit(requested.caused_by(&received)).await?;

        Ok(pending(received.id, session_id))
    }

    async fn read_message(&self, bot: &Bot, message_id: Uuid, user: &User) -> Result<BotMessageDetail> {
        let received = self.events.get_as::<ApiMessageReceived>(message_id).await?;
        let received = received
            .filter(|received| received.bot_id == bot.id && received.user_id == user.id)
            .ok_or(SessionError::MessageNotFound { message_id })?;

        let mut detail = pending(message_id, received.session_id.clone());
        let mut outcome = self.history.find_turn_outcome(message_id).await?;

        if let Some(TurnOutcome::Skipped(skipped)) = &outcome
            && let Some(answered_by) = skipped.answered_by
        {
            detail.answered_by = Some(answered_by);
            outcome = self.history.find_turn_outcome(answered_by).await?;
        }

        Ok(match outcome {
            None => detail,
            Some(TurnOutcome::Completed(turn)) => BotMessageDetail {
                status: BotMessageStatus::Completed,
                text: Some(turn.text.clone()),
                ..detail
            },
            Some(TurnOutcome::Skipped(turn)) => BotMessageDetail {
                status: BotMessageStatus::Skipped,
                reason: Some(turn.reason.to_string()),
                ..detail
            },
            Some(TurnOutcome::Failed(turn)) => BotMessageDetail {
                status: BotMessageStatus::Failed,
                reason: Some(turn.reason.clone()),
                ..detail
            },
        })
    }
}

fn pending(message_id: Uuid, session_id: String) -> BotMessageDetail {
    BotMessageDetail {
        message_id,
        session_id,
        status: BotMessageStatus::Pending,
        text: None,
        reason: None,
        answered_by: None,
    }
}
