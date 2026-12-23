use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use secrecy::SecretString;
use sha2::{Digest, Sha256};
use tanuki::prelude::*;
use tanuki::protocol::{Progress, Receipt, RuntimeEvent};

use crate::credential::Credential;
use crate::errors::WorkerError;

const FINAL_LIMIT: usize = 256;

type Fingerprint = [u8; 32];

#[derive(Default)]
pub struct Receipts(Vec<(Fingerprint, Receipt)>);

impl Receipts {
    pub fn find(&self, event: &RuntimeEvent) -> Result<Option<&Receipt>> {
        let position = usize::try_from(event.sequence - 1).unwrap_or(usize::MAX);

        if position == self.0.len() {
            return Ok(None);
        }

        match self.0.get(position) {
            Some((known, receipt)) if *known == fingerprint(event)? => Ok(Some(receipt)),
            _ => Err(WorkerError::MessageConflict.into()),
        }
    }

    pub fn add(&mut self, event: &RuntimeEvent, receipt: Receipt) -> Result {
        self.0.push((fingerprint(event)?, receipt));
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
