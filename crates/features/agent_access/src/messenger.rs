use std::time::Duration;

use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail, BotMessageStatus};
use tanuki::services::{Access, Approvals, BotConversation, Bots, TurnHistory};
use tokio::time::{Instant, sleep};

use crate::errors::TokenError;
use crate::schema::{
    AgentApproval, AgentDecision, AgentMessage, AgentReply, AgentTeamTask, ReachableBot, ReachableBots,
    ReplyQuery, StopRequest,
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
        Ok(describe(&bot, sent))
    }

    pub async fn wait_for_reply(&self, identity: &AgentIdentity, query: ReplyQuery) -> Result<AgentReply> {
        let deadline = Instant::now() + PATIENCE;

        loop {
            let reply = self.read(identity, &query.bot, query.message_id).await?;
            let settled = reply.status != BotMessageStatus::Pending || reply.awaiting_approval;

            if settled || !query.wait || Instant::now() >= deadline {
                return if query.wait { Ok(reply) } else { self.describe_work(identity, reply).await };
            }

            self.db.commit().await?;
            sleep(INTERVAL).await;
        }
    }

    pub async fn stop(&self, identity: &AgentIdentity, request: StopRequest) -> Result<AgentReply> {
        let bot = self.usable(&identity.user, &request.bot).await?;
        let found = self.conversation.stop_message(&bot, request.message_id, &identity.user).await?;
        Ok(describe(&bot, found))
    }

    pub async fn decide(&self, identity: &AgentIdentity, decision: AgentDecision) -> Result<AgentReply> {
        if !identity.can_approve {
            return Err(TokenError::CannotApprove.into());
        }

        let AgentDecision { bot: name, message_id, approval_id, approved } = decision;
        let waiting = self.read(identity, &name, message_id).await?.approvals;
        let asked = waiting.iter().find(|approval| approval.approval_id == approval_id);
        let asking = asked.ok_or(TokenError::NoApproval)?;

        let bot = self.usable(&identity.user, &asking.bot).await?;
        self.approvals.decide(&bot, &identity.user, approval_id, approved).await?;
        self.read(identity, &name, message_id).await
    }

    async fn read(&self, identity: &AgentIdentity, name: &str, message_id: Uuid) -> Result<AgentReply> {
        let user = &identity.user;
        let bot = self.usable(user, name).await?;
        let found = self.conversation.read_message(&bot, message_id, user).await?;
        let answering = found.answered_by.unwrap_or(found.message_id);
        let waiting = match found.status {
            BotMessageStatus::Pending => self.approvals.list_waiting(answering, user).await?,
            _ => Vec::new(),
        };
        let page = waiting.first().and_then(|waiting| self.approval_page(&waiting.bot));
        let decidable = waiting.iter().filter(|_| identity.can_approve).filter_map(AgentApproval::read);

        Ok(AgentReply {
            awaiting_approval: !waiting.is_empty(),
            approval_page: page,
            approvals: decidable.collect(),
            ..describe(&bot, found)
        })
    }

    async fn describe_work(&self, identity: &AgentIdentity, reply: AgentReply) -> Result<AgentReply> {
        let bot = self.usable(&identity.user, &reply.bot).await?;
        let found = self.conversation.read_message(&bot, reply.message_id, &identity.user).await?;
        let answering = found.answered_by.unwrap_or(found.message_id);
        let entries = self.history.read_progress(answering).await?.entries;
        let mut team_tasks = self.history.list_team_tasks(answering).await?;

        if !team_tasks.is_empty() {
            let reachable = self.list_bots(&identity.user).await?.bots;
            team_tasks.retain(|task| reachable.iter().any(|bot| bot.name == task.bot));
        }

        Ok(AgentReply {
            progress: Some(entries).filter(|entries| !entries.is_empty()),
            team_tasks: team_tasks.into_iter().map(AgentTeamTask::from).collect(),
            ..reply
        })
    }

    async fn usable(&self, user: &User, name: &str) -> Result<Bot> {
        let bot = self.bots.get(name).await?;
        self.access.require(&bot, Some(user.id), BotAccessLevel::Use).await?;
        Ok(bot)
    }

    fn approval_page(&self, bot: &str) -> Option<String> {
        let public = self.context.settings.public_url.as_ref()?.as_str().trim_end_matches('/');
        let path = self.context.registry.approvals_path(bot)?;
        Some(format!("{public}{path}"))
    }
}

fn describe(bot: &Bot, message: BotMessageDetail) -> AgentReply {
    AgentReply {
        bot: bot.name.clone(),
        message_id: message.message_id,
        conversation_id: message.session_id,
        status: message.status,
        text: message.text,
        reason: message.reason,
        awaiting_approval: false,
        approval_page: None,
        approvals: Vec::new(),
        progress: None,
        team_tasks: Vec::new(),
    }
}
