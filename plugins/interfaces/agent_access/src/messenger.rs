use std::time::Duration;

use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::protocol::ActivityEntry;
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail, BotMessageStatus};
use tanuki::schema::control::ApprovalDetail;
use tanuki::services::{Access, Approvals, BotConversation, Bots, TurnHistory};
use tokio::time::{Instant, sleep};

use crate::errors::TokenError;
use crate::queries;
use crate::schema::{
    AgentApproval, AgentDecision, AgentMessage, AgentReply, ReachableBot, ReachableBots, ReplyQuery,
    StopRequest,
};
use crate::tokens::AgentIdentity;

const PATIENCE: Duration = Duration::from_secs(25);
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Service)]
pub struct Messenger {
    db: Db,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    conversation: Dep<dyn BotConversation>,
    approvals: Dep<dyn Approvals>,
    history: Dep<dyn TurnHistory>,
}

impl Messenger {
    pub async fn list_bots(&self, user: &User) -> Result<ReachableBots> {
        let reachable = self.access.accessible(self.bots.list().await?, Some(user.id)).await?;
        let item = |bot: Bot| ReachableBot {
            name: bot.name,
            display_name: bot.display_name,
            description: bot.description,
        };
        Ok(ReachableBots { bots: reachable.into_iter().map(item).collect() })
    }

    pub async fn send(&self, identity: &AgentIdentity, message: AgentMessage) -> Result<AgentReply> {
        let user = &identity.user;
        let bot = self.usable(user, &message.bot).await?;
        let draft = BotMessageCreate { session_id: message.conversation_id, text: message.text };
        let sent = self.conversation.send_message(&bot, draft, user).await?;
        Ok(self.describe(&bot, sent, false, Vec::new()))
    }

    pub async fn wait_for_reply(&self, identity: &AgentIdentity, query: ReplyQuery) -> Result<AgentReply> {
        let deadline = Instant::now() + PATIENCE;

        loop {
            let reply = self.read(identity, &query.bot, query.message_id).await?;
            let settled = reply.status != BotMessageStatus::Pending || reply.awaiting_approval;

            if settled || !query.wait || Instant::now() >= deadline {
                let progress = if query.wait { None } else { self.find_progress(identity, &query).await? };
                return Ok(AgentReply { progress, ..reply });
            }

            self.db.commit().await?;
            sleep(INTERVAL).await;
        }
    }

    pub async fn stop(&self, identity: &AgentIdentity, request: StopRequest) -> Result<AgentReply> {
        let bot = self.usable(&identity.user, &request.bot).await?;
        let found = self.conversation.stop_message(&bot, request.message_id, &identity.user).await?;
        Ok(self.describe(&bot, found, false, Vec::new()))
    }

    pub async fn decide(&self, identity: &AgentIdentity, decision: AgentDecision) -> Result<AgentReply> {
        if !identity.can_approve {
            return Err(TokenError::CannotApprove.into());
        }

        let AgentDecision { bot: name, message_id, approval_id, approved } = decision;
        let waiting = self.read(identity, &name, message_id).await?.approvals;
        if waiting.iter().all(|approval| approval.approval_id != approval_id) {
            return Err(TokenError::NoApproval.into());
        }

        let bot = self.usable(&identity.user, &name).await?;
        self.approvals.decide(&bot, &identity.user, approval_id, approved).await?;
        self.read(identity, &name, message_id).await
    }

    async fn read(&self, identity: &AgentIdentity, name: &str, message_id: Uuid) -> Result<AgentReply> {
        let user = &identity.user;
        let bot = self.usable(user, name).await?;
        let found = self.conversation.read_message(&bot, message_id, user).await?;
        let answering = found.answered_by.unwrap_or(found.message_id);
        let waiting = match found.status {
            BotMessageStatus::Pending => {
                queries::find_waiting_request(&self.db, bot.id, answering, utc_now()).await?
            }
            _ => None,
        };

        let approvals = match waiting {
            Some(request_id) if identity.can_approve => self.list_approvals(user, &bot, request_id).await?,
            _ => Vec::new(),
        };
        Ok(self.describe(&bot, found, waiting.is_some(), approvals))
    }

    async fn find_progress(
        &self,
        identity: &AgentIdentity,
        query: &ReplyQuery,
    ) -> Result<Option<Vec<ActivityEntry>>> {
        let bot = self.usable(&identity.user, &query.bot).await?;
        let found = self.conversation.read_message(&bot, query.message_id, &identity.user).await?;
        let answering = found.answered_by.unwrap_or(found.message_id);
        let entries = self.history.read_progress(answering).await?.entries;
        Ok(Some(entries).filter(|entries| !entries.is_empty()))
    }

    async fn list_approvals(&self, user: &User, bot: &Bot, request_id: Uuid) -> Result<Vec<AgentApproval>> {
        let pending = self.approvals.list_pending(bot, user).await?;
        let waiting = pending.into_iter().filter(|approval| approval.request_id == request_id);
        let item = |approval: ApprovalDetail| AgentApproval {
            approval_id: approval.id,
            tool: approval.tool,
            arguments: approval.arguments,
        };
        Ok(waiting.map(item).collect())
    }

    async fn usable(&self, user: &User, name: &str) -> Result<Bot> {
        let bot = self.bots.get(name).await?;
        self.access.require(&bot, Some(user.id), BotAccessLevel::Use).await?;
        Ok(bot)
    }

    fn describe(
        &self,
        bot: &Bot,
        message: BotMessageDetail,
        awaiting_approval: bool,
        approvals: Vec<AgentApproval>,
    ) -> AgentReply {
        AgentReply {
            bot: bot.name.clone(),
            message_id: message.message_id,
            conversation_id: message.session_id,
            status: message.status,
            text: message.text,
            reason: message.reason,
            awaiting_approval,
            approval_page: self.approval_page(bot).filter(|_| awaiting_approval),
            approvals,
            progress: None,
        }
    }

    fn approval_page(&self, bot: &Bot) -> Option<String> {
        let public = self.context.settings.public_url.as_ref()?.as_str().trim_end_matches('/');
        let path = self.context.registry.approvals_path(&bot.name)?;
        Some(format!("{public}{path}"))
    }
}
