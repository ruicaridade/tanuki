use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use tanuki::prelude::*;
use tanuki::protocol::AccountKind;
use tanuki::text;

text!(pub SignInCode(1..=2000) matching r"^\S+$");

#[schema]
#[derive(Default)]
pub enum WorkerState {
    #[default]
    Ready,
    Draining,
    Revoked,
}

#[schema]
pub struct WorkerUpdate {
    pub state: WorkerState,
}

#[schema]
pub struct WorkerDetail {
    pub worker: Uuid,
    pub models: BTreeSet<String>,
    pub seen: DateTime<Utc>,
    pub online: bool,
    pub execution: Option<Uuid>,
    pub state: WorkerState,
}

#[schema]
pub enum AccountStatus {
    SignedOut,
    SigningIn,
    SignedIn,
    SigningOut,
}

#[schema]
pub struct SignInCreate {
    #[garde(length(max = 200))]
    pub method: String,
}

#[schema]
pub struct SignInAnswer {
    pub code: SignInCode,
}

#[schema]
pub struct SignInDetail {
    pub link: String,
    pub code: Option<String>,
    pub wants_code: bool,
}

#[schema]
pub struct AccountDetail {
    pub kind: Option<AccountKind>,
    pub status: AccountStatus,
    pub changed_at: Option<DateTime<Utc>>,
    pub sign_in: Option<SignInDetail>,
    pub problem: Option<String>,
    pub can_edit: bool,
}
