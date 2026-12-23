use std::sync::{Arc, Mutex, PoisonError};

use tanuki::checkpoints::Place;
use tanuki::prelude::async_trait;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::engine::{MATCHES, PARALLEL, SERIAL};

pub struct Capacity {
    parallel: Slots,
    serial: Slots,
    matches: Slots,
}

#[derive(Clone)]
struct Slots {
    all: Arc<Semaphore>,
    background: Arc<Semaphore>,
}

struct Permits {
    _background: Option<OwnedSemaphorePermit>,
    _any: OwnedSemaphorePermit,
}

pub struct Slot {
    slots: Slots,
    background: bool,
    held: Mutex<Option<Permits>>,
}

impl Capacity {
    pub const QUEUES: [&'static str; 3] = [PARALLEL, SERIAL, MATCHES];

    pub fn new(concurrency: u32) -> Self {
        let slots = || Slots::new(concurrency as usize);
        Self { parallel: slots(), serial: slots(), matches: slots() }
    }

    pub async fn enter(&self, queue: &str, background: bool) -> Option<Slot> {
        let slots = match queue {
            SERIAL => &self.serial,
            MATCHES => &self.matches,
            _ => &self.parallel,
        };
        let permits = slots.acquire(background).await?;

        Some(Slot { slots: slots.clone(), background, held: Mutex::new(Some(permits)) })
    }

    pub fn close(&self) {
        for slots in [&self.parallel, &self.serial, &self.matches] {
            slots.background.close();
            slots.all.close();
        }
    }
}

impl Slots {
    fn new(concurrency: usize) -> Self {
        let background = concurrency.saturating_sub(1).max(1);
        Self { all: Arc::new(Semaphore::new(concurrency)), background: Arc::new(Semaphore::new(background)) }
    }

    async fn acquire(&self, background: bool) -> Option<Permits> {
        let background =
            if background { Some(self.background.clone().acquire_owned().await.ok()?) } else { None };
        Some(Permits { _background: background, _any: self.all.clone().acquire_owned().await.ok()? })
    }
}

impl Slot {
    fn hold(&self, permits: Option<Permits>) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = permits;
    }
}

#[async_trait]
impl Place for Slot {
    fn leave(&self) {
        self.hold(None);
    }

    async fn retake(&self) {
        self.hold(self.slots.acquire(self.background).await);
    }
}
