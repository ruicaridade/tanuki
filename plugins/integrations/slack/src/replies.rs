use tanuki::prelude::*;
use tanuki::services::Bots;

use crate::events::SlackMessageReceived;
use crate::messenger::Messenger;

const HOP_LIMIT_REACTION: &str = "octagonal_sign";
const ADMINS: &str = "a Tanuki admin";

#[derive(Service)]
#[service(dyn Replies<SlackMessageReceived>)]
pub struct SlackReplies {
    messenger: Dep<Messenger>,
    bots: Dep<dyn Bots>,
}

#[async_trait]
impl Replies<SlackMessageReceived> for SlackReplies {
    async fn post_message(
        &self,
        message: &On<BotMessageRequested>,
        origin: &On<SlackMessageReceived>,
    ) -> Result {
        let place = origin.place(message.bot_id);
        self.messenger.post_bot_message(place.clone(), message, message.envelope().causation_id).await?;

        if message.ends_turn {
            return Ok(());
        }

        self.messenger.resume_typing(&place, message.envelope().causation_id).await
    }

    async fn end_turn(&self, turn: &On<BotTurnCompleted>, origin: &On<SlackMessageReceived>) -> Result {
        self.messenger.clear_typing(&origin.place(turn.bot_id())).await
    }

    async fn post_notice(
        &self,
        notice: &On<BotNoticeRequested>,
        origin: &On<SlackMessageReceived>,
    ) -> Result {
        self.messenger.post_message(origin.place(notice.bot_id), &notice.text, None, None).await
    }

    async fn mark_hop_limit(&self, turn: &On<BotTurnSkipped>, origin: &On<SlackMessageReceived>) -> Result {
        let place = origin.place(turn.bot_id());

        self.messenger.clear_typing(&place).await?;
        self.messenger.add_reaction(&place, &origin.ts, HOP_LIMIT_REACTION).await
    }

    async fn refuse_access(
        &self,
        turn: &On<BotTurnSkipped>,
        origin: &On<SlackMessageReceived>,
    ) -> Result<bool> {
        let (Some(bot), Some(user_id)) = (self.bots.find(turn.bot_id()).await?, &origin.user_id) else {
            return Ok(false);
        };

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };
        let text = match turn.turn.initiator_user_id {
            Some(_) => format!("You don't have access to {name} yet. Ask {owners} to share it with you."),
            None => format!(
                "I can't tell which Tanuki account is yours, so {name} can't answer you. It answers full \
                members of this Slack workspace who have confirmed their email address. Guests and people \
                from other workspaces can ask {ADMINS} for another way in."
            ),
        };

        if origin.is_direct() {
            self.messenger.post_message(origin.place(bot.id), &text, None, None).await?;
            return Ok(true);
        }

        self.messenger.post_ephemeral(&origin.aside(bot.id), user_id, &text).await
    }
}
