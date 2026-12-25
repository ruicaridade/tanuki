use chrono::{DateTime, TimeDelta, Utc};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::stored_by_name;

const SILENCE_LIMIT: TimeDelta = TimeDelta::seconds(45);
const OFFER_LASTS: TimeDelta = TimeDelta::minutes(15);

#[schema]
pub enum AccountState {
    Requested,
    Working,
    SignedIn,
    Failed,
}

stored_by_name!(AccountState);

pub struct Account {
    pub id: Uuid,
    pub bot_id: Uuid,
    pub state: AccountState,
    pub method: Option<String>,
    pub link: Option<String>,
    pub code: Option<String>,
    pub wants_code: bool,
    pub problem: Option<String>,
    pub changed_at: DateTime<Utc>,
    pub seen_at: Option<DateTime<Utc>>,
}

impl Account {
    pub fn is_abandoned(&self) -> bool {
        let silent = |since: DateTime<Utc>, limit| utc_now() - since > limit;

        if self.method.is_none() {
            return false;
        }

        match self.state {
            AccountState::Requested => silent(self.changed_at, OFFER_LASTS),
            AccountState::Working => self.seen_at.is_none_or(|seen_at| silent(seen_at, SILENCE_LIMIT)),
            AccountState::SignedIn | AccountState::Failed => false,
        }
    }

    pub fn is_signing_in(&self) -> bool {
        self.method.is_some()
            && matches!(self.state, AccountState::Requested | AccountState::Working)
            && !self.is_abandoned()
    }
}
