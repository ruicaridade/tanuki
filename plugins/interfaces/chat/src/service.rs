use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageCreate, BotMessageStatus};
use tanuki::services::{Access, Approvals, BotConversation, Bots, TurnHistory};

use crate::errors::ThreadError;
use crate::models::ChatThread;
use crate::queries;
use crate::schema::{ChatMessageCreate, ChatText, ThreadDetail, ThreadFilter, ThreadPatch, ThreadStatus};

const PAGE: i64 = 40;
const TITLE_LENGTH: usize = 100;

#[derive(Service)]
pub struct ChatService {
    db: Db,
    events: EventSink,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    conversation: Dep<dyn BotConversation>,
    history: Dep<dyn TurnHistory>,
    approvals: Dep<dyn Approvals>,
}

impl ChatService {
    pub async fn count_settled(&self, user: &User) -> Result<i64> {
        queries::count_settled_threads(&self.db, user.id, &self.bot_ids(user).await?).await
    }

    pub async fn list(&self, user: &User, filter: &ThreadFilter) -> Result<Vec<ChatThread>> {
        queries::list_threads(&self.db, user.id, &self.bot_ids(user).await?, filter, PAGE).await
    }

    pub async fn read(
        &self,
        user: &User,
        bot: &Bot,
        thread_id: Uuid,
        before: Option<Uuid>,
    ) -> Result<ThreadDetail> {
        let found = queries::find_thread(&self.db, user.id, bot.id, thread_id).await?;
        let thread = found.ok_or(ThreadError::NotFound)?;
        let mut messages = Vec::new();

        for message in queries::list_thread_messages(&self.db, &thread, before, PAGE).await? {
            let activity = match message.replies {
                Some(_) => None,
                None => Some(self.history.read_progress(message.id).await?),
            };
            messages.push(message.list_item(activity.filter(|activity| !activity.entries.is_empty())));
        }

        let approvals = if thread.awaiting_approval {
            self.approvals.list_waiting(thread.last_message_id, user).await?
        } else {
            Vec::new()
        };
        Ok(ThreadDetail { thread: thread.list_item(), messages, approvals })
    }

    pub async fn send(&self, user: &User, bot: &Bot, message: ChatMessageCreate) -> Result<ChatThread> {
        let ChatMessageCreate { thread_id, text } = message;
        let Some(thread_id) = thread_id else {
            return self.open(user, bot, text).await;
        };

        let known = self.locked(user, bot, thread_id).await?;
        let thread = ChatThread {
            archived: false,
            status: ThreadStatus::Working,
            last_message_id: self.deliver(user, bot, thread_id, &text).await?,
            updated_at: utc_now(),
            ..known
        };

        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.updated()).await?;
        Ok(thread)
    }

    pub async fn stop(&self, user: &User, bot: &Bot, thread_id: Uuid) -> Result<ChatThread> {
        let known = self.locked(user, bot, thread_id).await?;

        if known.status != ThreadStatus::Working {
            return Ok(known);
        }

        let message = self.conversation.stop_message(bot, known.last_message_id, user).await?;
        if message.status != BotMessageStatus::Skipped {
            return Ok(known);
        }

        let thread = ChatThread {
            status: ThreadStatus::Idle,
            awaiting_approval: false,
            updated_at: utc_now(),
            ..known
        };
        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.status_changed()).await?;
        Ok(thread)
    }

    pub async fn patch(
        &self,
        user: &User,
        bot: &Bot,
        thread_id: Uuid,
        changes: ThreadPatch,
    ) -> Result<ChatThread> {
        let known = self.locked(user, bot, thread_id).await?;
        let title = changes.title.map_or_else(|| known.title.clone(), String::from);
        let archived = changes.archived.unwrap_or(known.archived);

        if archived && known.status == ThreadStatus::Working {
            return Err(ThreadError::Working.into());
        }

        let acknowledged = changes.acknowledge_message_id == Some(known.last_message_id)
            && matches!(known.status, ThreadStatus::Done | ThreadStatus::Failed);
        let status = if archived || acknowledged { ThreadStatus::Idle } else { known.status };
        let edited = title != known.title || archived != known.archived;

        if !edited && status == known.status {
            return Ok(known);
        }

        let restored = known.archived && !archived;
        let updated_at = if restored { utc_now() } else { known.updated_at };
        let thread = ChatThread { title, archived, status, updated_at, ..known };
        queries::update_thread(&self.db, &thread).await?;

        if edited {
            self.events.emit(thread.updated()).await?;
        } else {
            self.events.emit(thread.status_changed()).await?;
        }

        Ok(thread)
    }

    async fn open(&self, user: &User, bot: &Bot, text: ChatText) -> Result<ChatThread> {
        let id = Uuid::now_v7();
        let thread = ChatThread {
            id,
            user_id: user.id,
            bot_id: bot.id,
            title: title_of(&text),
            archived: false,
            status: ThreadStatus::Working,
            awaiting_approval: false,
            last_message_id: self.deliver(user, bot, id, &text).await?,
            updated_at: utc_now(),
        };

        queries::create_thread(&self.db, &thread).await?;
        self.events.emit(thread.created()).await?;
        Ok(thread)
    }

    async fn deliver(&self, user: &User, bot: &Bot, thread_id: Uuid, text: &ChatText) -> Result<Uuid> {
        let message = BotMessageCreate {
            session_id: Some(thread_id.simple().to_string().parse().expect("a UUID is a session ID")),
            text: text.parse().expect("chat accepts no more than a bot does"),
        };

        Ok(self.conversation.send_message(bot, message, user).await?.message_id)
    }

    async fn locked(&self, user: &User, bot: &Bot, thread_id: Uuid) -> Result<ChatThread> {
        let found = queries::find_thread_for_update(&self.db, user.id, bot.id, thread_id).await?;
        Ok(found.ok_or(ThreadError::NotFound)?)
    }

    async fn bot_ids(&self, user: &User) -> Result<Vec<Uuid>> {
        let bots = self.access.accessible(self.bots.list().await?, Some(user.id)).await?;
        Ok(bots.into_iter().map(|bot| bot.id).collect())
    }
}

fn title_of(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = line.chars().take(TITLE_LENGTH).collect();
    title.trim_end().to_owned()
}
