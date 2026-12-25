use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::hooks::{HookError, HookWaiting};
use crate::queries::checkpoint;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalMark {
    position: usize,
    pending: Vec<String>,
}

#[async_trait]
pub trait Place: Send + Sync {
    fn leave(&self);

    async fn retake(&self);
}

pub struct Journal {
    db: Db,
    request_id: Uuid,
    place: Option<Arc<dyn Place>>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    recorded: HashMap<String, String>,
    steps: HashSet<String>,
    pending: Vec<String>,
    position: usize,
}

impl Journal {
    pub async fn load(db: Db, request_id: Uuid) -> Result<Self> {
        let mut state = State::default();

        for saved in checkpoint::list_checkpoints(&db, request_id).await? {
            let result = saved.result.ok_or_else(|| HookError::Uncertain(saved.step.clone()))?;
            state.recorded.insert(saved.step, result);
        }

        state.steps.extend(state.recorded.keys().cloned());
        state.steps.extend(checkpoint::list_approval_steps(&db, request_id).await?);

        Ok(Self { db, request_id, place: None, state: Mutex::new(state) })
    }

    pub fn holding(self, place: Arc<dyn Place>) -> Self {
        Self { place: Some(place), ..self }
    }

    pub async fn rest<T>(&self, wait: impl Future<Output = Result<T>>) -> Result<T> {
        self.db.commit().await?;

        let Some(place) = &self.place else {
            return wait.await;
        };

        place.leave();
        let outcome = wait.await;

        let settled = match &outcome {
            Err(error) if !error.is::<HookWaiting>() => self.db.rollback().await,
            _ => self.db.commit().await,
        };

        place.retake().await;
        settled.and(outcome)
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    pub fn request_id(&self) -> Uuid {
        self.request_id
    }

    pub fn recorded(&self, step: &str) -> Option<String> {
        self.state().recorded.get(step).cloned()
    }

    pub fn position(&self) -> usize {
        self.state().position
    }

    pub fn resume(&self, position: usize) {
        let mut state = self.state();
        let mut ordered: Vec<_> = state.steps.iter().map(|step| (index_of(step), step.clone())).collect();
        ordered.sort();

        state.position = ordered.last().map_or(position, |(last, _)| position.max(*last));
        state.pending =
            ordered.into_iter().filter(|(index, _)| *index > position).map(|(_, step)| step).collect();
    }

    pub fn mark(&self) -> JournalMark {
        let state = self.state();
        JournalMark { position: state.position, pending: state.pending.clone() }
    }

    pub fn rewind(&self, mark: JournalMark) {
        let mut state = self.state();
        state.position = mark.position;
        state.pending = mark.pending;
    }

    pub fn replay(&self, name: &str) -> Option<String> {
        self.state().replay(name)
    }

    pub fn replay_recorded(&self, name: &str) -> Option<String> {
        let mut state = self.state();
        let State { pending, recorded, .. } = &mut *state;
        let position =
            pending.iter().position(|step| names(step, name) && recorded.contains_key(step.as_str()))?;
        recorded.get(&pending.remove(position)).cloned()
    }

    pub fn next_step(&self, name: &str) -> Result<String> {
        let mut state = self.state();

        if let Some(pending) = state.replay(name) {
            return Ok(pending);
        }

        state.position += 1;
        let step = format!("{}:{name}", state.position);

        if state.position <= state.recorded.len() && !state.recorded.contains_key(&step) {
            return Err(HookError::ReplayConflict(step).into());
        }

        Ok(step)
    }

    pub fn check_replay(&self) -> Result {
        let state = self.state();

        if state.position < state.recorded.len() {
            let reason = "turn ended before all saved steps were replayed".to_owned();
            return Err(HookError::ReplayConflict(reason).into());
        }

        Ok(())
    }

    pub async fn save(&self, step: &str, result: &str) -> Result {
        checkpoint::create_checkpoint(&self.db, self.request_id, step, Some(result), None).await?;
        self.db.commit().await
    }

    pub async fn reserve(&self, step: &str) -> Result<Uuid> {
        let operation_id = Uuid::new_v4();
        checkpoint::create_checkpoint(&self.db, self.request_id, step, None, Some(operation_id)).await?;
        self.db.commit().await?;
        Ok(operation_id)
    }

    pub async fn finish(&self, step: &str, result: &str) -> Result {
        checkpoint::update_checkpoint(&self.db, self.request_id, step, result).await?;
        self.db.commit().await
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn replay(&mut self, name: &str) -> Option<String> {
        let position = self.pending.iter().position(|step| names(step, name))?;
        Some(self.pending.remove(position))
    }
}

fn names(step: &str, name: &str) -> bool {
    step.split_once(':').is_some_and(|(_, found)| found == name)
}

fn index_of(step: &str) -> usize {
    step.split_once(':').and_then(|(index, _)| index.parse().ok()).unwrap_or_default()
}
