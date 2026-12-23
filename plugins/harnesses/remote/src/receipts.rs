use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use secrecy::SecretString;
use sha2::{Digest, Sha256};
use tanuki::prelude::*;
use tanuki::protocol::{Progress, Receipt, RuntimeEvent};

use crate::credential::Credential;
use crate::errors::WorkerError;

const FINAL_LIMIT: usize = 256;
const RECENT_LIMIT: usize = 64;

type Fingerprint = [u8; 32];

#[derive(Default)]
pub struct Receipts {
    recent: VecDeque<(Fingerprint, Receipt)>,
    last: u64,
}

impl Receipts {
    pub fn find(&self, event: &RuntimeEvent) -> Result<Option<&Receipt>> {
        if event.sequence == self.last + 1 {
            return Ok(None);
        }

        match self.recent.iter().find(|(_, receipt)| receipt.sequence == event.sequence) {
            Some((known, receipt)) if *known == fingerprint(event)? => Ok(Some(receipt)),
            _ => Err(WorkerError::MessageConflict.into()),
        }
    }

    pub fn add(&mut self, event: &RuntimeEvent, receipt: Receipt) -> Result {
        self.recent.push_front((fingerprint(event)?, receipt));
        self.recent.truncate(RECENT_LIMIT);
        self.last = event.sequence;
        Ok(())
    }
}

struct FinalReceipt {
    execution: Uuid,
    token: SecretString,
    event: Fingerprint,
    receipt: Receipt,
}

#[derive(Default)]
pub struct FinalReceipts(Mutex<VecDeque<FinalReceipt>>);

impl FinalReceipts {
    pub fn admits(&self, execution: Uuid, credential: &Credential) -> bool {
        let recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        recent.iter().any(|known| known.execution == execution && credential.matches(&known.token))
    }

    pub fn find(
        &self,
        execution: Uuid,
        credential: &Credential,
        event: &RuntimeEvent,
    ) -> Result<Option<Receipt>> {
        if !matches!(event.progress, Progress::Completed(_)) {
            return Ok(None);
        }

        let event = fingerprint(event)?;
        let recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = recent.iter().find(|known| {
            known.execution == execution && known.event == event && credential.matches(&known.token)
        });
        Ok(known.map(|known| known.receipt.clone()))
    }

    pub fn add(
        &self,
        execution: Uuid,
        token: SecretString,
        event: &RuntimeEvent,
        receipt: Receipt,
    ) -> Result {
        let event = fingerprint(event)?;
        let mut recent = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        recent.push_front(FinalReceipt { execution, token, event, receipt });
        recent.truncate(FINAL_LIMIT);
        Ok(())
    }
}

fn fingerprint(event: &RuntimeEvent) -> Result<Fingerprint> {
    Ok(Sha256::digest(serde_json::to_vec(event)?).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(sequence: u64) -> RuntimeEvent {
        RuntimeEvent { sequence, progress: Progress::Heartbeat }
    }

    #[test]
    fn events_arrive_in_order_and_recent_ones_can_repeat() {
        let mut receipts = Receipts::default();
        assert!(receipts.find(&event(0)).is_err());

        for sequence in 1..=RECENT_LIMIT as u64 + 1 {
            assert!(receipts.find(&event(sequence)).unwrap().is_none());
            receipts.add(&event(sequence), Receipt::new(sequence)).unwrap();
        }

        assert_eq!(receipts.recent.len(), RECENT_LIMIT);
        assert!(receipts.find(&event(0)).is_err());
        assert!(receipts.find(&event(1)).is_err());
        assert_eq!(receipts.find(&event(2)).unwrap().unwrap().sequence, 2);
        assert!(receipts.find(&event(RECENT_LIMIT as u64 + 3)).is_err());
    }
}
