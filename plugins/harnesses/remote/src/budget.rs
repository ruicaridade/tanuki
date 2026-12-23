use std::sync::Arc;

use tanuki::prelude::*;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::errors::WorkerError;
use crate::files::FILE_LIMIT;

pub const TRANSFER_BYTES: usize = 256 * 1024 * 1024;

pub type Reservation = OwnedSemaphorePermit;

#[derive(Clone)]
pub struct TransferBudget(Arc<Semaphore>);

impl TransferBudget {
    pub fn new(bytes: usize) -> Self {
        Self(Arc::new(Semaphore::new(bytes.clamp(FILE_LIMIT, Semaphore::MAX_PERMITS))))
    }

    pub async fn reserve(&self, bytes: usize) -> Result<Reservation> {
        let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
        let reserved = self.0.clone().acquire_many_owned(bytes).await;
        Ok(reserved.map_err(|_| WorkerError::LeaseClosed)?)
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

    #[tokio::test]
    async fn a_transfer_waits_until_the_budget_has_room() {
        let budget = TransferBudget::new(FILE_LIMIT);
        let first = budget.reserve(FILE_LIMIT).await.unwrap();

        assert!(timeout(Duration::from_millis(20), budget.clone().reserve(1)).await.is_err());

        drop(first);
        assert!(timeout(Duration::from_secs(1), budget.reserve(1)).await.is_ok());
    }
}
