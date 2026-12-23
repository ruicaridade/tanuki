use std::collections::BTreeMap;
use std::mem;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::protocol::{Assignment, Registration};
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use crate::credential::Credential;
use crate::errors::{DispatchError, WorkerError};
use crate::files::POLL_TIMEOUT;
use crate::lease::{Claim, Holder, Lease, Leased, Line, Requirements};
use crate::receipts::FinalReceipts;
use crate::schema::{WorkerDetail, WorkerState};
use crate::settings::{RuntimePool, RuntimeSettings};

pub const SILENCE_LIMIT: Duration = Duration::from_secs(45);
const FORGET_AFTER: TimeDelta = TimeDelta::hours(1);

struct Worker {
    registration: Registration,
    seen: DateTime<Utc>,
    state: WorkerState,
}

#[derive(Default)]
struct Board {
    leases: BTreeMap<Uuid, Lease>,
    workers: BTreeMap<Uuid, Worker>,
    draining: bool,
}

pub struct Dispatcher {
    pub settings: RuntimeSettings,
    pub finals: FinalReceipts,
    board: Mutex<Board>,
    changed: watch::Sender<()>,
}

pub struct Offer<'a> {
    pub lease: Leased,
    execution: Uuid,
    dispatcher: &'a Dispatcher,
}

impl Dispatcher {
    pub fn new(settings: RuntimeSettings) -> Self {
        Self {
            settings,
            finals: FinalReceipts::default(),
            board: Mutex::default(),
            changed: watch::Sender::new(()),
        }
    }

    pub fn offer(&self, execution: Uuid, requirements: Requirements) -> Result<Offer<'_>> {
        if !self.settings.pools.iter().any(|pool| requirements.met_by(&pool.models, &pool.placement)) {
            return Err(DispatchError::Refused("No compatible worker pool").into());
        }

        let (lease, leased) = Lease::open(requirements);
        self.change(|board| board.leases.insert(execution, lease));
        Ok(Offer { lease: leased, execution, dispatcher: self })
    }

    pub async fn claim(
        &self,
        credential: &Credential,
        registration: Registration,
    ) -> Result<Option<Assignment>> {
        let worker = registration.worker;
        self.register(credential, registration)?;

        match timeout(POLL_TIMEOUT, self.match_turn(worker)).await {
            Ok(assignment) => Ok(Some(assignment?.await.map_err(|_| WorkerError::Conflict)?)),
            Err(_) => Ok(None),
        }
    }

    pub fn line(&self, execution: Uuid, credential: &Credential) -> Result<Line> {
        let board = self.board();
        let lease = board.leases.get(&execution);
        let open = lease.filter(|lease| !lease.revoked.is_cancelled() && credential.matches(&lease.token));
        Ok(open.ok_or(WorkerError::Credential)?.line.clone())
    }

    pub fn list_workers(&self) -> Vec<WorkerDetail> {
        let (board, now) = (self.board(), utc_now());

        board
            .workers
            .iter()
            .map(|(identifier, worker)| WorkerDetail {
                worker: *identifier,
                models: worker.registration.models.clone(),
                placement: worker.registration.placement,
                seen: worker.seen,
                online: (now - worker.seen).to_std().unwrap_or_default() < SILENCE_LIMIT,
                execution: board.execution_of(*identifier),
                state: worker.state,
            })
            .collect()
    }

    pub fn check_updatable(&self, identifier: Uuid) -> Result {
        match self.board().workers.get(&identifier).map(|worker| worker.state) {
            None => Err(WorkerError::NotFound.into()),
            Some(WorkerState::Revoked) => Err(WorkerError::Conflict.into()),
            Some(WorkerState::Ready | WorkerState::Draining) => Ok(()),
        }
    }

    pub fn update_worker(&self, identifier: Uuid, state: WorkerState) {
        self.change(|board| {
            if let Some(worker) = board.workers.get_mut(&identifier) {
                worker.state = state;
            }

            if state == WorkerState::Revoked {
                board
                    .leases
                    .values()
                    .filter(|lease| lease.is_held_by(identifier))
                    .for_each(|lease| lease.revoked.cancel());
            }
        });
    }

    pub fn settle_approval(&self, topic: &str) {
        self.change(|board| board.leases.values_mut().for_each(|lease| lease.settle_approval(topic)));
    }

    pub async fn drain(&self) {
        let resumable = self.settings.resumable();
        let mut changes = self.changed.subscribe();
        self.change(|board| board.draining = true);

        while self.board().leases.values().any(|lease| lease.blocks_shutdown(resumable)) {
            let _ = changes.changed().await;
        }
    }

    fn register(&self, credential: &Credential, registration: Registration) -> Result {
        let accepts = |pool: &&RuntimePool| credential.matches(&pool.token);
        let pool = self.settings.pools.iter().find(accepts).ok_or(WorkerError::Credential)?;

        if registration.runtime != self.settings.name()
            || registration.harness != self.settings.harness
            || registration.placement != pool.placement
            || !registration.models.iter().all(|model| pool.models.contains(model))
        {
            return Err(WorkerError::Refused.into());
        }

        let (mut board, now) = (self.board(), utc_now());

        if !board.workers.contains_key(&registration.worker) {
            board.forget_idle_workers(now);
        }

        let busy = board.execution_of(registration.worker).is_some();
        let worker = board.workers.entry(registration.worker).or_insert_with(|| Worker {
            registration: registration.clone(),
            seen: now,
            state: WorkerState::Ready,
        });

        if busy || worker.registration != registration {
            return Err(WorkerError::Conflict.into());
        }

        worker.seen = now;
        Ok(())
    }

    async fn match_turn(&self, worker: Uuid) -> Result<oneshot::Receiver<Assignment>> {
        let mut changes = self.changed.subscribe();

        loop {
            if let Some(assignment) = self.board().claim_for(worker)? {
                return Ok(assignment);
            }

            let _ = changes.changed().await;
        }
    }

    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change<T>(&self, edit: impl FnOnce(&mut Board) -> T) -> T {
        let edited = edit(&mut self.board());
        self.changed.send_replace(());
        edited
    }
}

impl Board {
    fn execution_of(&self, worker: Uuid) -> Option<Uuid> {
        self.leases.iter().find(|(_, lease)| lease.is_held_by(worker)).map(|(execution, _)| *execution)
    }

    fn forget_idle_workers(&mut self, now: DateTime<Utc>) {
        let leases = &self.leases;

        self.workers.retain(|identifier, worker| {
            now - worker.seen <= FORGET_AFTER
                || worker.state != WorkerState::Ready
                || leases.values().any(|lease| lease.is_held_by(*identifier))
        });
    }

    fn claim_for(&mut self, identifier: Uuid) -> Result<Option<oneshot::Receiver<Assignment>>> {
        let worker = self.workers.get(&identifier).ok_or(WorkerError::Refused)?;

        match worker.state {
            WorkerState::Revoked => return Err(WorkerError::Refused.into()),
            WorkerState::Draining => return Ok(None),
            WorkerState::Ready if self.draining => return Ok(None),
            WorkerState::Ready => {}
        }

        let Registration { models, placement, .. } = &worker.registration;
        let suited = self.leases.values_mut().find(|lease| {
            matches!(lease.holder, Holder::Awaited(_)) && lease.requirements.met_by(models, placement)
        });
        let Some(lease) = suited else {
            return Ok(None);
        };
        let (assign, assignment) = oneshot::channel();

        if let Holder::Awaited(claimed) = mem::replace(&mut lease.holder, Holder::Worker(identifier)) {
            let _ = claimed.send(Claim { worker: identifier, placement: *placement, assign });
        }

        Ok(Some(assignment))
    }
}

impl Offer<'_> {
    pub async fn claimed(&mut self) -> Result<Claim> {
        let claimed = (&mut self.lease.claimed).await;
        Ok(claimed.map_err(|_| DispatchError::Interrupted("Worker stopped responding"))?)
    }

    pub fn saw(&self, worker: Uuid) {
        if let Some(worker) = self.dispatcher.board().workers.get_mut(&worker) {
            worker.seen = utc_now();
        }
    }

    pub fn wait_for_approval(&self, topic: String) -> Option<oneshot::Receiver<()>> {
        self.dispatcher
            .change(|board| board.leases.get_mut(&self.execution).map(|lease| lease.wait_for_approval(topic)))
    }
}

impl Drop for Offer<'_> {
    fn drop(&mut self) {
        self.dispatcher.change(|board| board.leases.remove(&self.execution));
    }
}
