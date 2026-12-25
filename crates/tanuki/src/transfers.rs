use std::sync::Arc;

use bytes::Bytes;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const TRANSFER_BYTES: usize = 256 * 1024 * 1024;

pub type Reservation = OwnedSemaphorePermit;

#[derive(Clone)]
pub struct TransferBudget {
    room: Arc<Semaphore>,
    bytes: usize,
}

struct Reserved {
    content: Bytes,
    _reservation: Reservation,
}

impl AsRef<[u8]> for Reserved {
    fn as_ref(&self) -> &[u8] {
        &self.content
    }
}

pub fn reserved(content: Bytes, reservation: Reservation) -> Bytes {
    Bytes::from_owner(Reserved { content, _reservation: reservation })
}

impl TransferBudget {
    pub fn new(bytes: usize) -> Self {
        Self { room: Arc::new(Semaphore::new(bytes.min(u32::MAX as usize))), bytes }
    }

    pub async fn reserve(&self, bytes: usize) -> Reservation {
        let bytes = u32::try_from(bytes.min(self.bytes)).unwrap_or(u32::MAX);
        let reserved = self.room.clone().acquire_many_owned(bytes).await;
        reserved.expect("the semaphore is never closed")
    }
}

impl Default for TransferBudget {
    fn default() -> Self {
        Self::new(TRANSFER_BYTES)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;
    use crate::protocol::LARGEST_FILE;

    #[tokio::test]
    async fn a_transfer_waits_until_the_budget_has_room() {
        let budget = TransferBudget::new(LARGEST_FILE);
        let first = budget.reserve(LARGEST_FILE).await;

        assert!(timeout(Duration::from_millis(20), budget.clone().reserve(1)).await.is_err());

        let content = reserved("hello".into(), first);
        let copy = content.clone();
        drop(content);
        assert!(timeout(Duration::from_millis(20), budget.reserve(1)).await.is_err());

        drop(copy);
        assert!(timeout(Duration::from_secs(1), budget.reserve(1)).await.is_ok());
    }
}
