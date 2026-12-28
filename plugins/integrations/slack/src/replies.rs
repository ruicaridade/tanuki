use serde::de::DeserializeOwned;
use tanuki_plugin::protocol::{ReplyAnswer, ReplyRequest, ReplyStep};
use tracing::warn;

use crate::desk::Desk;
use crate::errors::{Failure, Result};
use crate::events::SlackMessageReceived;
use crate::messenger::Messenger;
use crate::turns::{MessageRequested, NoticeRequested, Turn, origin_of};

const HOP_LIMIT_REACTION: &str = "octagonal_sign";
const ADMINS: &str = "a Tanuki admin";

pub struct Replies<'a> {
    pub desk: &'a Desk,
}

impl Replies<'_> {
    pub async fn answer(&self, request: &ReplyRequest) -> Result<ReplyAnswer> {
        let origin = origin_of(&request.origin)?;

        match request.step {
            ReplyStep::PostMessage => self.post_message(request, &origin).await,
            ReplyStep::EndTurn => self.end_turn(&read(request)?, &origin).await,
            ReplyStep::PostNotice => self.post_notice(&read(request)?, &origin).await,
            ReplyStep::MarkHopLimit => self.mark_hop_limit(&read(request)?, &origin).await,
            ReplyStep::RefuseAccess => self.refuse_access(&read(request)?, &origin).await,
        }
    }

    async fn post_message(
        &self,
        request: &ReplyRequest,
        origin: &SlackMessageReceived,
    ) -> Result<ReplyAnswer> {
        let message: MessageRequested = read(request)?;
        let messenger = Messenger { desk: self.desk };
        let place = origin.place(message.bot_id);
        let request_id = request.event.causation_id;
        let events = messenger.post_bot_message(place.clone(), &message, request_id).await?;

        if !message.ends_turn
            && let Err(error) = messenger.resume_typing(&place, request_id).await
        {
            warn!(%error, "slack typing status not resumed");
        }

        Ok(ReplyAnswer { told: true, events })
    }

    async fn end_turn(&self, turn: &Turn, origin: &SlackMessageReceived) -> Result<ReplyAnswer> {
        Messenger { desk: self.desk }.clear_typing(&origin.place(turn.bot_id)).await?;
        Ok(ReplyAnswer::default())
    }

    async fn post_notice(
        &self,
        notice: &NoticeRequested,
        origin: &SlackMessageReceived,
    ) -> Result<ReplyAnswer> {
        let messenger = Messenger { desk: self.desk };
        let posted = messenger.post_message(origin.place(notice.bot_id), &notice.text, None, None).await?;
        Ok(ReplyAnswer { told: true, events: vec![posted] })
    }

    async fn mark_hop_limit(&self, turn: &Turn, origin: &SlackMessageReceived) -> Result<ReplyAnswer> {
        let messenger = Messenger { desk: self.desk };
        let place = origin.place(turn.bot_id);

        messenger.clear_typing(&place).await?;
        messenger.add_reaction(&place, &origin.ts, HOP_LIMIT_REACTION).await?;
        Ok(ReplyAnswer::default())
    }

    async fn refuse_access(&self, turn: &Turn, origin: &SlackMessageReceived) -> Result<ReplyAnswer> {
        let messenger = Messenger { desk: self.desk };
        let bot = self.desk.core.find_bot(turn.bot_id).await;
        let bot = bot.map_err(|refusal| Failure::Core(refusal).unwritten())?;
        let (Some(bot), Some(user_id)) = (bot, &origin.user_id) else {
            return Ok(ReplyAnswer::default());
        };

        let name = &bot.display_name;
        let owners = turn.owner_emails.join(" or ");
        let owners = if owners.is_empty() { ADMINS } else { &owners };
        let text = match turn.initiator_user_id {
            Some(_) => format!("You don't have access to {name} yet. Ask {owners} to share it with you."),
            None => format!(
                "I can't tell which Tanuki account is yours, so {name} can't answer you. It answers full \
                members of this Slack workspace who have confirmed their email address. Guests and people \
                from other workspaces can ask {ADMINS} for another way in."
            ),
        };

        if origin.is_direct() {
            let posted = messenger.post_message(origin.place(bot.id), &text, None, None).await?;
            return Ok(ReplyAnswer { told: true, events: vec![posted] });
        }

        let told = messenger.post_ephemeral(&origin.aside(bot.id), user_id, &text).await?;
        Ok(ReplyAnswer { told, events: Vec::new() })
    }
}

fn read<T: DeserializeOwned>(request: &ReplyRequest) -> Result<T> {
    Ok(serde_json::from_value(request.event.data.clone().into())?)
}
