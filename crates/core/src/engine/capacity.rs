use tokio::sync::{Semaphore, SemaphorePermit};

use crate::engine::{MATCHES, PARALLEL, SERIAL};

pub struct Capacity {
    parallel: Slots,
    serial: Slots,
    matches: Slots,
}

struct Slots {
    all: Semaphore,
    background: Semaphore,
}

pub struct Slot<'a> {
    _background: Option<SemaphorePermit<'a>>,
    _any: SemaphorePermit<'a>,
}

impl Capacity {
    pub const QUEUES: [&'static str; 3] = [PARALLEL, SERIAL, MATCHES];

    pub fn new(concurrency: u32) -> Self {
        let slots = || Slots::new(concurrency as usize);
        Self { parallel: slots(), serial: slots(), matches: slots() }
    }

    pub async fn enter(&self, queue: &str, background: bool) -> Option<Slot<'_>> {
        let slots = match queue {
            SERIAL => &self.serial,
            MATCHES => &self.matches,
            _ => &self.parallel,
        };

        let background = if background { Some(slots.background.acquire().await.ok()?) } else { None };
        Some(Slot { _background: background, _any: slots.all.acquire().await.ok()? })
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
        Self { all: Semaphore::new(concurrency), background: Semaphore::new(background) }
    }
}
