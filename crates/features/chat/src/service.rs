use std::collections::HashSet;

use tanuki::clock::utc_now;
use tanuki::models::TeamTask;
use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageCreate, BotMessageStatus};
use tanuki::services::{Access, Approvals, BotConversation, Bots, Teams, TurnHistory};

use crate::errors::ThreadError;
use crate::models::{ChatThread, Place};
use crate::queries;
use crate::schema::{ChatText, ThreadDetail, ThreadPlace, ThreadStatus};

const PAGE: i64 = 40;

#[derive(Service)]
pub struct ChatService {
    db: Db,
    events: EventSink,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    teams: Dep<dyn Teams>,
    conversation: Dep<dyn BotConversation>,
    history: Dep<dyn TurnHistory>,
    approvals: Dep<dyn Approvals>,
}

impl ChatService {
    pub async fn read(
        &self,
        user: &User,
        bot: &Bot,
        place: ThreadPlace,
        before: Option<Uuid>,
    ) -> Result<ThreadDetail> {
        let place = self.locate(user, bot, place).await?;

        match queries::find_thread(&self.db, &place).await? {
            Some(thread) => self.describe(user, bot, thread, before).await,
            None => Ok(ThreadDetail { thread: None, messages: Vec::new(), approvals: Vec::new() }),
        }
    }

    pub async fn send(
        &self,
        user: &User,
        bot: &Bot,
        place: ThreadPlace,
        text: &ChatText,
    ) -> Result<ChatThread> {
        let place = self.locate(user, bot, place).await?;
        let known = self.open(user, &place).await?;
        let message = BotMessageCreate {
            session_id: Some(known.session_id.simple().to_string().parse().expect("a UUID is a session ID")),
            text: text.parse().expect("chat accepts no more than a bot does"),
        };
        let sent = match known.audience() {
            MessageAudience::Private => self.conversation.send_message(bot, message, user).await?,
            MessageAudience::Shared => self.conversation.send_shared_message(bot, message, user).await?,
        };

        let thread = ChatThread {
            status: ThreadStatus::Working,
            last_message_id: Some(sent.message_id),
            updated_at: utc_now(),
            ..known
        };
        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.updated(user.id)).await?;
        Ok(thread)
    }

    pub async fn stop(&self, user: &User, bot: &Bot, place: ThreadPlace) -> Result<ChatThread> {
        let known = self.locked(user, bot, place).await?;
        let Some(last_message_id) = known.last_message_id else {
            return Ok(known);
        };

        let message = self.conversation.stop_message(bot, last_message_id, user).await?;

        if known.status != ThreadStatus::Working || message.status != BotMessageStatus::Skipped {
            return Ok(known);
        }

        let thread = ChatThread { status: ThreadStatus::Idle, updated_at: utc_now(), ..known };
        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.status_changed(user.id)).await?;
        Ok(thread)
    }

    pub async fn start_fresh(&self, user: &User, bot: &Bot, place: ThreadPlace) -> Result<ChatThread> {
        let known = self.locked(user, bot, place).await?;

        if known.status == ThreadStatus::Working {
            return Err(ThreadError::Working.into());
        }

        if known.session_started_at >= known.updated_at {
            return Ok(known);
        }

        let now = utc_now();
        let session_id = queries::create_session(&self.db, known.id, now).await?;
        let thread = ChatThread { status: ThreadStatus::Idle, session_id, session_started_at: now, ..known };
        queries::update_thread(&self.db, &thread).await?;
        self.events.emit(thread.updated(user.id)).await?;
        Ok(thread)
    }

    pub async fn list_previous(
        &self,
        user: &User,
        bot: &Bot,
        before: Option<Uuid>,
    ) -> Result<Vec<ChatThread>> {
        queries::list_previous_threads(&self.db, user.id, bot.id, before, PAGE).await
    }

    pub async fn read_previous(
        &self,
        user: &User,
        bot: &Bot,
        thread_id: Uuid,
        before: Option<Uuid>,
    ) -> Result<ThreadDetail> {
        let found = queries::find_previous_thread(&self.db, user.id, bot.id, thread_id).await?;
        self.describe(user, bot, found.ok_or(ThreadError::NotFound)?, before).await
    }

    async fn describe(
        &self,
        user: &User,
        bot: &Bot,
        thread: ChatThread,
        before: Option<Uuid>,
    ) -> Result<ThreadDetail> {
        let usable = self.usable_teammates(user, bot).await?;
        let mut messages = Vec::new();
        let mut approvals = Vec::new();

        let found = queries::list_thread_messages(&self.db, &thread, before, PAGE).await?;
        let ids: Vec<_> = found.iter().map(|message| message.id).collect();
        let mut replies = self.history.list_replies(&ids).await?;

        for message in found {
            let replies = replies.remove(&message.id).unwrap_or_default();
            let activity = match message.is_completed() {
                true => None,
                false => Some(self.history.read_progress(message.id).await?),
            };

            if message.outcome.is_none() {
                approvals.extend(self.approvals.list_waiting(message.id, user).await?);
            }

            let tasks = self.list_tasks(message.id, &usable).await?;
            messages.push(message.list_item(replies, activity, tasks));
        }

        Ok(ThreadDetail { thread: Some(thread.summary()), messages, approvals })
    }

    async fn usable_teammates(&self, user: &User, bot: &Bot) -> Result<HashSet<String>> {
        if !self.teams.list_joined(bot).await?.iter().any(|team| team.leads) {
            return Ok(HashSet::new());
        }

        let bots = self.access.accessible(self.bots.list().await?, Some(user.id)).await?;
        Ok(bots.into_iter().map(|bot| bot.name).collect())
    }

    async fn list_tasks(&self, message_id: Uuid, usable: &HashSet<String>) -> Result<Vec<TeamTask>> {
        if usable.is_empty() {
            return Ok(Vec::new());
        }

        let mut tasks = self.history.list_team_tasks(message_id).await?;
        tasks.retain(|task| usable.contains(&task.bot));
        Ok(tasks)
    }

    async fn locate(&self, user: &User, bot: &Bot, place: ThreadPlace) -> Result<Place> {
        let team_id = match place.team {
            Some(name) => {
                let joined = self.teams.list_joined(bot).await?;
                let team = joined.into_iter().find(|team| team.leads && team.name == name);
                Some(team.ok_or(ThreadError::TeamNotFound { name })?.id)
            }
            None => None,
        };
        let user_id = match place.audience {
            MessageAudience::Private => Some(user.id),
            MessageAudience::Shared => None,
        };

        Ok(Place { bot_id: bot.id, team_id, user_id })
    }

    async fn open(&self, user: &User, place: &Place) -> Result<ChatThread> {
        let now = utc_now();
        let created = queries::create_thread(&self.db, place, now).await?;

        if let Some(thread_id) = created {
            queries::create_session(&self.db, thread_id, now).await?;
        }

        let found = queries::find_thread_for_update(&self.db, place).await?;
        let thread = found.ok_or(ThreadError::NotFound)?;

        if created.is_some() {
            self.events.emit(thread.created(user.id)).await?;
        }

        Ok(thread)
    }

    async fn locked(&self, user: &User, bot: &Bot, place: ThreadPlace) -> Result<ChatThread> {
        let place = self.locate(user, bot, place).await?;
        let found = queries::find_thread_for_update(&self.db, &place).await?;
        Ok(found.ok_or(ThreadError::NotFound)?)
    }
}
