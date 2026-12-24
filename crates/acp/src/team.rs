use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use uuid::Uuid;

use crate::client::{ExpertTask, TaskStatus};
use crate::editor::Editor;
use crate::errors::{AdapterError, Result};
use crate::narration::Narration;
use crate::protocol::{State, StopReason, Text, Update};

const FAILED: &str = "It ended without an answer.";
const SKIPPED: &str = "It never started, because the tasks reached their spending limit.";

pub struct Team {
    editor: Arc<Editor>,
    parent: String,
    lead: String,
    states: BTreeMap<String, Option<State>>,
    narrations: HashMap<Uuid, Narration>,
    finished: HashSet<Uuid>,
}

impl Team {
    pub fn new(editor: Arc<Editor>, parent: String, lead: String) -> Self {
        Self {
            editor,
            parent,
            lead,
            states: BTreeMap::new(),
            narrations: HashMap::new(),
            finished: HashSet::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    pub fn session_of(&self, bot: &str) -> Option<String> {
        self.states.contains_key(bot).then(|| self.child(bot))
    }

    pub fn follow(&mut self, tasks: Vec<ExpertTask>) -> Result<()> {
        let mut bots = BTreeMap::<String, Vec<ExpertTask>>::new();

        for task in tasks {
            bots.entry(task.bot.clone()).or_default().push(task);
        }

        for (bot, tasks) in bots {
            self.follow_bot(&bot, tasks)?;
        }

        Ok(())
    }

    pub fn end(&mut self, state: &State) -> Result<()> {
        let is_working =
            |state: &Option<State>| matches!(state, Some(State::Running | State::RequiresAction));
        let working: Vec<_> =
            self.states.iter().filter(|(_, state)| is_working(state)).map(|(bot, _)| bot.clone()).collect();

        for bot in working {
            self.report(&bot, state.clone())?;
        }

        Ok(())
    }

    fn follow_bot(&mut self, bot: &str, tasks: Vec<ExpertTask>) -> Result<()> {
        if !self.states.contains_key(bot)
            && let Some(task) = tasks.first()
        {
            self.announce(bot, task)?;
        }

        let state = state_of(&tasks);
        let is_working = matches!(state, Some(State::Running | State::RequiresAction));
        let is_new = |task: &ExpertTask| {
            !matches!(task.status, TaskStatus::Queued | TaskStatus::Skipped)
                && !self.narrations.contains_key(&task.task_id)
        };

        if let Some(state) = state.clone().filter(|_| is_working) {
            self.report(bot, state)?;
        } else if tasks.iter().any(is_new) {
            self.report(bot, State::Running)?;
        }

        for task in tasks {
            self.follow_task(bot, task)?;
        }

        match state {
            Some(state) if !is_working => self.report(bot, state),
            _ => Ok(()),
        }
    }

    fn follow_task(&mut self, bot: &str, task: ExpertTask) -> Result<()> {
        let waiting = matches!(task.status, TaskStatus::Queued | TaskStatus::Skipped);

        if waiting || self.finished.contains(&task.task_id) {
            return Ok(());
        }

        if !self.narrations.contains_key(&task.task_id) {
            self.brief(bot, &task)?;
        }

        let Some(narration) = self.narrations.get_mut(&task.task_id) else {
            return Ok(());
        };
        narration.follow(task.progress)?;

        if task.status == TaskStatus::Completed {
            narration.finish(&task.result.unwrap_or_default())?;
        }

        if task.status != TaskStatus::Running {
            self.finished.insert(task.task_id);
        }

        Ok(())
    }

    fn announce(&mut self, bot: &str, task: &ExpertTask) -> Result<()> {
        let announcement = Update::Subagent {
            session_id: self.child(bot),
            title: Some(task.bot_display_name.clone()),
            description: Some(task.description.clone()),
            state: None,
        };
        self.states.insert(bot.to_owned(), None);
        self.editor.update(&self.parent, announcement)
    }

    fn brief(&mut self, bot: &str, task: &ExpertTask) -> Result<()> {
        let child = self.child(bot);
        let message = Update::SessionMessage {
            message_id: task.task_id,
            sender_session_id: self.parent.clone(),
            recipient_session_id: child.clone(),
            content: [Text { text: task.text.clone() }],
        };
        self.editor.update(&child, message)?;

        let narration = Narration::new(self.editor.clone(), child, task.task_id);
        self.narrations.insert(task.task_id, narration);
        Ok(())
    }

    fn report(&mut self, bot: &str, state: State) -> Result<()> {
        let child = self.child(bot);
        let known = self.states.insert(bot.to_owned(), Some(state.clone()));

        if known.flatten().as_ref() == Some(&state) {
            return Ok(());
        }

        self.editor.update(&child, Update::State(state.clone()))?;
        let mirrored =
            Update::Subagent { session_id: child, title: None, description: None, state: Some(state) };
        self.editor.update(&self.parent, mirrored)
    }

    fn child(&self, bot: &str) -> String {
        format!("{}:{}:{bot}", self.parent, self.lead)
    }
}

fn state_of(tasks: &[ExpertTask]) -> Option<State> {
    let running = |task: &&ExpertTask| task.status == TaskStatus::Running;

    if tasks.iter().filter(running).any(|task| task.awaiting_approval) {
        return Some(State::RequiresAction);
    }

    if tasks.iter().any(|task| task.status == TaskStatus::Running) {
        return Some(State::Running);
    }

    let last = tasks.iter().rev().find(|task| task.status != TaskStatus::Queued)?;
    let failed = |reason: &str| {
        let reason = last.result.clone().unwrap_or_else(|| reason.to_owned());
        State::failed(AdapterError::Refused(reason).failure())
    };

    Some(match last.status {
        TaskStatus::Stopped => State::stopped(StopReason::Cancelled),
        TaskStatus::Failed => failed(FAILED),
        TaskStatus::Skipped => failed(SKIPPED),
        TaskStatus::Queued | TaskStatus::Running | TaskStatus::Completed => {
            State::stopped(StopReason::EndTurn)
        }
    })
}
