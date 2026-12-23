use std::time::Duration;

use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail, BotMessageStatus};
use tanuki::services::{Access, BotConversation, Bots};
use tokio::time::{Instant, sleep};

use crate::queries;
use crate::schema::{AgentMessage, AgentReply, ReachableBot, ReachableBots, ReplyQuery};

const PATIENCE: Duration = Duration::from_secs(25);
const INTERVAL: Duration = Duration::from_secs(1);

#[derive(Service)]
pub struct Messenger {
    db: Db,
    context: Dep<Context>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    conversation: Dep<dyn BotConversation>,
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

    pub async fn send(&self, user: &User, message: AgentMessage) -> Result<AgentReply> {
        let bot = self.usable(user, &message.bot).await?;
        let draft = BotMessageCreate { session_id: message.conversation_id, text: message.text };
        let sent = self.conversation.send_message(&bot, draft, user).await?;
        Ok(self.describe(&bot, sent, false))
    }

    pub async fn wait_for_reply(&self, user: &User, query: ReplyQuery) -> Result<AgentReply> {
        let deadline = Instant::now() + PATIENCE;

        loop {
            let reply = self.read(user, &query).await?;
            let settled = reply.status != BotMessageStatus::Pending || reply.awaiting_approval;

            if settled || Instant::now() >= deadline {
                return Ok(reply);
            }

            self.db.commit().await?;
            sleep(INTERVAL).await;
        }
    }

    async fn read(&self, user: &User, query: &ReplyQuery) -> Result<AgentReply> {
        let bot = self.usable(user, &query.bot).await?;
        let found = self.conversation.read_message(&bot, query.message_id, user).await?;
        let answering = found.answered_by.unwrap_or(found.message_id);
        let awaiting_approval = found.status == BotMessageStatus::Pending
            && queries::exists_pending_approval(&self.db, answering, utc_now()).await?;
        Ok(self.describe(&bot, found, awaiting_approval))
    }

    async fn usable(&self, user: &User, name: &str) -> Result<Bot> {
        let bot = self.bots.get(name).await?;
        self.access.require(&bot, Some(user.id), BotAccessLevel::Use).await?;
        Ok(bot)
    }

    fn describe(&self, bot: &Bot, message: BotMessageDetail, awaiting_approval: bool) -> AgentReply {
        AgentReply {
            bot: bot.name.clone(),
            message_id: message.message_id,
            conversation_id: message.session_id,
            status: message.status,
            text: message.text,
            reason: message.reason,
            awaiting_approval,
            approval_page: self.approval_page(bot).filter(|_| awaiting_approval),
        }
    }

    fn approval_page(&self, bot: &Bot) -> Option<String> {
        let public = self.context.settings.public_url.as_ref()?.as_str().trim_end_matches('/');
        let path = self.context.registry.approvals_path(&bot.name)?;
        Some(format!("{public}{path}"))
    }
}
