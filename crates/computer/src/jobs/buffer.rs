use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use bytes::Bytes;
use tokio::sync::watch;

use crate::error::{ComputerError, Result};

const CAPACITY: usize = 8 * 1024 * 1024;

pub struct Buffer {
    held: Mutex<Held>,
    changed: watch::Sender<()>,
}

#[derive(Default)]
struct Held {
    start: u64,
    bytes: VecDeque<u8>,
    closed: bool,
}

impl Held {
    fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }
}

impl Default for Buffer {
    fn default() -> Self {
        Self { held: Mutex::default(), changed: watch::Sender::new(()) }
    }
}

impl Buffer {
    pub async fn append(&self, bytes: &[u8]) {
        let mut changes = self.changed.subscribe();

        loop {
            {
                let mut held = self.held();
                if held.closed {
                    return;
                }
                if held.bytes.is_empty() || held.bytes.len() + bytes.len() <= CAPACITY {
                    held.bytes.extend(bytes);
                    break;
                }
            }
            if changes.changed().await.is_err() {
                return;
            }
        }

        self.changed.send_replace(());
    }

    pub fn close(&self) {
        self.held().closed = true;
        self.changed.send_replace(());
    }

    pub fn end(&self) -> u64 {
        self.held().end()
    }

    pub fn read(&self, from: u64, limit: usize) -> Result<Bytes> {
        let mut held = self.held();
        if from < held.start || from > held.end() {
            return Err(ComputerError::Offset(held.start));
        }

        let read = usize::try_from(from - held.start).unwrap_or(usize::MAX).min(held.bytes.len());
        held.bytes.drain(..read);
        held.start = from;
        let content = held.bytes.iter().take(limit).copied().collect();
        drop(held);

        if read > 0 {
            self.changed.send_replace(());
        }
        Ok(content)
    }

    pub async fn wait_beyond(&self, from: u64) {
        let mut changes = self.changed.subscribe();

        loop {
            {
                let held = self.held();
                if held.closed || held.end() != from {
                    return;
                }
            }
            if changes.changed().await.is_err() {
                return;
            }
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
