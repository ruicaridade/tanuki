use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use serde_json::json;
use tanuki::memory::{PUBLIC_MEMORY_ACTOR, private_memory_actor};
use tanuki::prelude::*;
use tanuki::schema::bot::{BotMessageCreate, BotMessageText};
use tanuki::schema::control::TaskStatus;
use tanuki::schema::turn::TurnInput;
use tanuki::services::{Access, BotConversation, Bots};
use utoipa::IntoParams;

use crate::prompts::PROMPTS;
use crate::queries::team as teams;
use crate::queries::team_thread::{
    self as queries, Thread, ThreadFilter, ThreadMessage, ThreadPage, ThreadReply, ThreadTask,
};
use crate::services::bot_message::API_MEMORY;
use crate::services::task::{shortened, teammate_conversation};
use crate::services::team::TeamService;

const THREADS: i64 = 20;
const JOINED_THREADS: i64 = 100;
const ENTRIES: usize = 50;
const SHOWN_TEXT: usize = 20_000;

#[derive(Debug, thiserror::Error, Failure)]
pub enum TeamThreadError {
    #[error("There is no such thread, or you can't see the conversation it belongs to")]
    #[failure(status = NOT_FOUND, name = "TeamThreadNotFoundError")]
    NotFound,
    #[error("{name} can't answer here, because someone who takes part in this thread has no access to it")]
    #[failure(status = CONFLICT, name = "TeammateUnavailableError")]
    Unavailable { name: String },
    #[error("Nobody you mentioned can answer here. Mention {names}, or nobody to write to the leader")]
    #[failure(status = UNPROCESSABLE_ENTITY, name = "TeammateNotFoundError")]
    Unknown { names: String },
    #[error("the message that started this turn is gone")]
    #[failure(permanent)]
    MessageMissing,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TeamThreadFilter {
    pub before: Option<Uuid>,
}

#[schema]
pub struct TeamThreadListItem {
    pub id: Uuid,
    pub team: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub working: bool,
}

#[schema]
pub struct TeamThreadDetail {
    pub id: Uuid,
    pub team: String,
    pub title: String,
    pub working: bool,
    pub leader: String,
    pub reachable: Vec<TeamThreadBot>,
    pub entries: Vec<TeamThreadEntry>,
}

#[schema]
pub struct TeamThreadBot {
    pub bot: String,
    pub display_name: String,
}

#[schema]
pub enum TeamThreadEntryKind {
    Message,
    Reply,
    Task,
    Check,
    Question,
}

#[schema]
pub struct TeamThreadEntry {
    pub id: Uuid,
    pub at: DateTime<Utc>,
    pub kind: TeamThreadEntryKind,
    pub message_id: Option<Uuid>,
    pub reply_to: Option<Uuid>,
    pub person: Option<String>,
    pub from: Option<TeamThreadBot>,
    pub to: Option<TeamThreadBot>,
    pub text: String,
    pub status: Option<TaskStatus>,
    pub reason: Option<String>,
    pub awaiting_approval: bool,
}

#[schema]
pub struct TeamMessageCreate {
    #[schemars(
        description = "Goes to the members it mentions, such as `@backend`, or to the leader when it mentions none"
    )]
    pub text: BotMessageText,
}

#[schema]
pub struct TeamMessageDetail {
    pub message_id: Uuid,
    pub sent_to: Vec<String>,
}

#[derive(Service)]
pub struct TeamThreadService {
    events: EventSink,
    teams: Dep<TeamService>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    conversation: Dep<dyn BotConversation>,
}

impl TeamThreadService {
    pub async fn list(
        &self,
        team: &str,
        before: Option<Uuid>,
        user: &User,
    ) -> Result<Vec<TeamThreadListItem>> {
        let team = self.teams.find_visible(team, &user.into()).await?;
        let bots = self.usable_bots(user).await?;
        let filter =
            ThreadFilter { team_id: Some(team.id), before, limit: THREADS, ..ThreadFilter::default() };
        Ok(self.find_threads(filter, &bots, user).await?.into_iter().map(summarize).collect())
    }

    pub async fn list_joined(&self, user: &User) -> Result<Vec<TeamThreadListItem>> {
        let bots = self.usable_bots(user).await?;
        let filter =
            ThreadFilter { participant_id: Some(user.id), limit: JOINED_THREADS, ..ThreadFilter::default() };
        Ok(self.find_threads(filter, &bots, user).await?.into_iter().map(summarize).collect())
    }

    pub async fn read(
        &self,
        team: &str,
        thread_id: Uuid,
        before: Option<Uuid>,
        user: &User,
    ) -> Result<TeamThreadDetail> {
        let team = self.teams.find_visible(team, &user.into()).await?;
        let bots = self.usable_bots(user).await?;
        let thread = self.get_thread(team.id, thread_id, &bots, user).await?;
        let leader = bots.get(&thread.leader_id).ok_or(TeamThreadError::NotFound)?;
        let people = self.people_with(&thread, user).await?;
        let reachable = self.reachable(&thread, leader, &people).await?;
        let entries = self.list_entries(&thread, before, &bots).await?;

        Ok(TeamThreadDetail {
            id: thread.id,
            team: thread.team,
            title: thread.title.unwrap_or_default(),
            working: thread.working,
            leader: leader.name.clone(),
            reachable: reachable.iter().map(name_of).collect(),
            entries,
        })
    }

    pub async fn send(
        &self,
        team: &str,
        thread_id: Uuid,
        text: &BotMessageText,
        user: &User,
    ) -> Result<TeamMessageDetail> {
        let db = self.events.db();
        let team = self.teams.find_visible(team, &user.into()).await?;
        let bots = self.usable_bots(user).await?;
        let thread = self.get_thread(team.id, thread_id, &bots, user).await?;
        let leader = bots.get(&thread.leader_id).ok_or(TeamThreadError::NotFound)?;
        let recipients = self.address(&thread, leader, text, user).await?;

        let latest = queries::get_latest_request(db, &thread).await?;
        let latest =
            self.events.get_as::<BotTurnRequested>(latest).await?.ok_or(TeamThreadError::NotFound)?;
        let message_id = Uuid::now_v7();
        let mut sent_to = Vec::new();

        for recipient in recipients {
            let message = TeamMessageReceived {
                bot_id: leader.id,
                team_id: thread.team_id,
                conversation_key: thread.conversation_key.clone(),
                recipient_id: recipient.id,
                user_id: user.id,
                message_id,
                text: text.to_string(),
                sent_as: None,
            };

            if recipient.id == leader.id {
                self.tell_leader(leader, message, text, &latest, user).await?;
            } else {
                self.tell_teammate(message, &latest, user).await?;
            }

            sent_to.push(recipient.name);
        }

        Ok(TeamMessageDetail { message_id, sent_to })
    }

    pub async fn introduce(&self, bot: &Bot, message: &TeamMessageReceived) -> Result<Option<TurnInput>> {
        let db = self.events.db();
        let Some(team) = teams::find_team(db, message.team_id).await? else {
            return Ok(None);
        };
        let Some(role) = teams::find_role(db, team.id, bot.id).await? else {
            return Ok(None);
        };
        let Some(leader) = self.bots.find(message.bot_id).await? else {
            return Ok(None);
        };

        for user_id in queries::list_people(db, leader.id, &message.conversation_key).await? {
            if !self.access.allows(bot, user_id, BotAccessLevel::Use).await? {
                return Ok(None);
            }
        }

        let details = json!({ "team": team.name, "role": role, "leader": leader.display_name });
        let context = PROMPTS.render("team_message.md.j2", details)?;
        let details = json!({ "team": team.name, "text": message.text, "original": false });
        let text = PROMPTS.render("team_message_text.md.j2", details)?;
        Ok(Some(TurnInput::new(context, text)))
    }

    pub async fn read_aside(&self, message_id: Uuid) -> Result<String> {
        let message = self.events.get_as::<TeamMessageReceived>(message_id).await?;
        let message = message.ok_or(TeamThreadError::MessageMissing)?;
        let team = teams::find_team(self.events.db(), message.team_id).await?;
        let details = json!({ "team": team.map(|team| team.name), "text": message.text, "original": true });
        PROMPTS.render("team_message_text.md.j2", details)
    }

    async fn tell_leader(
        &self,
        leader: &Bot,
        message: TeamMessageReceived,
        text: &BotMessageText,
        latest: &On<BotTurnRequested>,
        user: &User,
    ) -> Result {
        if self.events.get_as::<ApiMessageReceived>(latest.turn.origin_event_id).await?.is_some() {
            return self.continue_session(leader, message, text, latest, user).await;
        }

        let message = self.events.emit(message.caused_by(latest.envelope())).await?;
        let request = BotTurnRequested {
            turn: Turn { initiator_user_id: Some(user.id), ..latest.turn.clone() },
            actor_id: user.actor_id(),
            finished_batch_id: None,
            team_message_id: Some(message.id),
            ..latest.body().as_ref().clone()
        };
        self.events.emit(request.caused_by(&message)).await?;
        Ok(())
    }

    async fn continue_session(
        &self,
        leader: &Bot,
        message: TeamMessageReceived,
        text: &BotMessageText,
        latest: &On<BotTurnRequested>,
        user: &User,
    ) -> Result {
        let opening = self.events.get_as::<ApiMessageReceived>(latest.turn.origin_event_id).await?;
        let opening = opening.ok_or(TeamThreadError::NotFound)?;
        let session_id = opening.session_id.parse().map_err(|_| TeamThreadError::NotFound)?;
        let sent = BotMessageCreate { session_id: Some(session_id), text: text.clone() };
        let sent = match opening.audience {
            MessageAudience::Shared => self.conversation.send_shared_message(leader, sent, user).await?,
            MessageAudience::Private if opening.user_id == user.id => {
                self.conversation.send_message(leader, sent, user).await?
            }
            MessageAudience::Private => return Err(TeamThreadError::NotFound.into()),
        };
        let message = TeamMessageReceived { sent_as: Some(sent.message_id), ..message };
        self.events.emit(message.caused_by(latest.envelope())).await?;
        Ok(())
    }

    async fn tell_teammate(
        &self,
        message: TeamMessageReceived,
        latest: &On<BotTurnRequested>,
        user: &User,
    ) -> Result {
        let (bot_id, team_id) = (message.recipient_id, message.team_id);
        let conversation_key = teammate_conversation(&message.conversation_key, message.bot_id, bot_id);
        let message = self.events.emit(message.caused_by(latest.envelope())).await?;

        let request = BotTurnRequested {
            turn: Turn {
                bot_id,
                origin_event_id: message.id,
                origin_plugin: None,
                conversation_key,
                delivery: TurnDelivery::None,
                initiator_user_id: Some(user.id),
                task_id: None,
                team_id: Some(team_id),
            },
            background: false,
            isolated: false,
            subscription_id: None,
            actor_id: user.actor_id(),
            memory_actor_id: latest.memory_actor_id.clone(),
            instruction: None,
            finished_batch_id: None,
            team_message_id: Some(message.id),
        };
        self.events.emit(request.caused_by(&message)).await?;
        Ok(())
    }

    async fn address(&self, thread: &Thread, leader: &Bot, text: &str, user: &User) -> Result<Vec<Bot>> {
        let mentioned = mentions(text);
        let known = self.reachable(thread, leader, &[Some(user.id)]).await?;
        let people = self.people_with(thread, user).await?;
        let reachable = self.reachable(thread, leader, &people).await?;
        let mut recipients = Vec::new();

        for bot in known.into_iter().filter(|bot| mentioned.contains(bot.name.as_str())) {
            if !reachable.iter().any(|teammate| teammate.id == bot.id) {
                return Err(TeamThreadError::Unavailable { name: bot.name }.into());
            }

            recipients.push(bot);
        }

        if recipients.is_empty() && !mentioned.is_empty() {
            let names: Vec<_> = reachable.iter().map(|bot| format!("@{}", bot.name)).collect();
            return Err(TeamThreadError::Unknown { names: names.join(", ") }.into());
        }

        if recipients.is_empty() {
            recipients.push(leader.clone());
        }

        Ok(recipients)
    }

    async fn reachable(&self, thread: &Thread, leader: &Bot, people: &[Option<Uuid>]) -> Result<Vec<Bot>> {
        let team = self.teams.find_shared(leader, people, thread.team_id).await?;
        let teammates = team.into_iter().flat_map(|team| team.teammates).map(|(bot, _)| bot);
        Ok([leader.clone()].into_iter().chain(teammates).collect())
    }

    async fn people_with(&self, thread: &Thread, user: &User) -> Result<Vec<Option<Uuid>>> {
        let mut people =
            queries::list_people(self.events.db(), thread.leader_id, &thread.conversation_key).await?;
        people.push(Some(user.id));
        Ok(people)
    }

    async fn usable_bots(&self, user: &User) -> Result<HashMap<Uuid, Bot>> {
        let bots = self.access.accessible(self.bots.list().await?, Some(user.id)).await?;
        Ok(bots.into_iter().map(|bot| (bot.id, bot)).collect())
    }

    async fn get_thread(
        &self,
        team_id: Uuid,
        thread_id: Uuid,
        bots: &HashMap<Uuid, Bot>,
        user: &User,
    ) -> Result<Thread> {
        let filter = ThreadFilter {
            team_id: Some(team_id),
            thread_id: Some(thread_id),
            limit: 1,
            ..ThreadFilter::default()
        };
        let found = self.find_threads(filter, bots, user).await?;
        Ok(found.into_iter().next().ok_or(TeamThreadError::NotFound)?)
    }

    async fn find_threads(
        &self,
        filter: ThreadFilter<'_>,
        bots: &HashMap<Uuid, Bot>,
        user: &User,
    ) -> Result<Vec<Thread>> {
        let memory_actor_ids =
            [PUBLIC_MEMORY_ACTOR.to_owned(), private_memory_actor(&[API_MEMORY, &user.actor_id()])];
        let bot_ids: Vec<_> = bots.keys().copied().collect();
        let filter = ThreadFilter { memory_actor_ids: &memory_actor_ids, bot_ids: &bot_ids, ..filter };
        queries::list_threads(self.events.db(), filter).await
    }

    async fn list_entries(
        &self,
        thread: &Thread,
        before: Option<Uuid>,
        bots: &HashMap<Uuid, Bot>,
    ) -> Result<Vec<TeamThreadEntry>> {
        let db = self.events.db();
        let bot_ids: Vec<_> = bots.keys().copied().collect();
        let page =
            ThreadPage { thread, bot_ids: &bot_ids, before, limit: ENTRIES.try_into().unwrap_or(i64::MAX) };
        let name = |bot_id: Uuid| bots.get(&bot_id).map(name_of);

        let tasks = queries::list_tasks(db, &page).await?.into_iter().map(|task| show_task(task, name));
        let messages = queries::list_messages(db, &page).await?;
        let openings = queries::list_openings(db, &page).await?;
        let messages = messages.into_iter().chain(openings).map(|message| show_message(message, name));
        let results = queries::list_results(db, &page).await?;
        let replies = queries::list_replies(db, &page).await?;
        let replies = results.into_iter().chain(replies).map(|reply| show_reply(reply, name));

        let mut entries: Vec<_> = tasks.chain(messages).chain(replies).collect();
        entries.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.id));
        entries.truncate(ENTRIES);
        Ok(entries)
    }
}

fn summarize(thread: Thread) -> TeamThreadListItem {
    TeamThreadListItem {
        id: thread.id,
        team: thread.team,
        title: thread.title.unwrap_or_default(),
        started_at: thread.started_at,
        updated_at: thread.updated_at,
        working: thread.working,
    }
}

fn name_of(bot: &Bot) -> TeamThreadBot {
    TeamThreadBot { bot: bot.name.clone(), display_name: bot.display_name.clone() }
}

fn show_task(task: ThreadTask, name: impl Fn(Uuid) -> Option<TeamThreadBot>) -> TeamThreadEntry {
    TeamThreadEntry {
        id: task.id,
        at: task.created_at,
        kind: match (task.is_question, task.checks.is_some()) {
            (true, _) => TeamThreadEntryKind::Question,
            (false, true) => TeamThreadEntryKind::Check,
            (false, false) => TeamThreadEntryKind::Task,
        },
        message_id: None,
        reply_to: task.checks,
        person: None,
        from: name(task.asker_id),
        to: name(task.bot_id),
        text: shortened(&task.text, SHOWN_TEXT),
        awaiting_approval: task.awaiting_approval && task.status == TaskStatus::Running,
        status: Some(task.status),
        reason: None,
    }
}

fn show_message(message: ThreadMessage, name: impl Fn(Uuid) -> Option<TeamThreadBot>) -> TeamThreadEntry {
    let answered = message.reason.as_deref() == Some(TurnSkipReason::Answered.into());
    let status = match message.outcome.as_deref() {
        None => TaskStatus::Running,
        Some(BotTurnCompleted::NAME) => TaskStatus::Completed,
        Some(BotTurnSkipped::NAME) if answered => TaskStatus::Completed,
        Some(BotTurnSkipped::NAME) if message.reason.as_deref() == Some(TurnSkipReason::Stopped.into()) => {
            TaskStatus::Stopped
        }
        Some(_) => TaskStatus::Failed,
    };

    TeamThreadEntry {
        id: message.id,
        at: message.occurred_at,
        kind: TeamThreadEntryKind::Message,
        message_id: Some(message.message_id),
        reply_to: None,
        person: message.email,
        from: None,
        to: name(message.bot_id),
        text: shortened(&message.text, SHOWN_TEXT),
        awaiting_approval: message.awaiting_approval && status == TaskStatus::Running,
        reason: message.reason.filter(|_| status == TaskStatus::Failed),
        status: Some(status),
    }
}

fn show_reply(reply: ThreadReply, name: impl Fn(Uuid) -> Option<TeamThreadBot>) -> TeamThreadEntry {
    TeamThreadEntry {
        id: reply.id,
        at: reply.occurred_at,
        kind: TeamThreadEntryKind::Reply,
        message_id: None,
        reply_to: reply.reply_to,
        person: None,
        from: name(reply.bot_id),
        to: reply.asker_id.and_then(name),
        text: shortened(&reply.text, SHOWN_TEXT),
        status: Some(if reply.failed { TaskStatus::Failed } else { TaskStatus::Completed }),
        reason: None,
        awaiting_approval: false,
    }
}

fn mentions(text: &str) -> BTreeSet<&str> {
    let is_word = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let starts = text.match_indices('@').filter(|(at, _)| !text[..*at].ends_with(is_word));

    starts
        .map(|(at, _)| {
            let rest = &text[at + 1..];
            &rest[..rest.find(|character| !is_word(character)).unwrap_or(rest.len())]
        })
        .filter(|name| !name.is_empty())
        .collect()
}
