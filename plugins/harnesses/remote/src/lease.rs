use std::sync::Arc;
use std::time::Duration;

use secrecy::SecretString;
use tanuki::prelude::*;
use tanuki::protocol::{Assignment, IsolationPolicy, Placement, Receipt, RuntimeEvent};
use tanuki::schema::mcp::{McpRequest, McpResponse};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::budget::TransferBudget;
use crate::credential::{Credential, issue_token};
use crate::errors::WorkerError;
use crate::files::WorkerFiles;

const INBOX_LIMIT: usize = 32;

pub type Reply<T> = oneshot::Sender<Result<T, WorkerError>>;

pub enum Message {
    Event(RuntimeEvent, Reply<Receipt>),
    Call(McpRequest, Reply<Option<McpResponse>>),
}

pub struct Requirements {
    pub model: String,
    pub policies: [IsolationPolicy; 2],
    pub timeout: Duration,
    pub person: Option<Uuid>,
}

impl Requirements {
    pub fn time_limit(&self) -> Duration {
        let limits = self.policies.iter().filter_map(|policy| policy.timeout_seconds);
        limits.map(|seconds| Duration::from_secs(seconds.into())).fold(self.timeout, Duration::min)
    }

    pub fn met_by<'a>(&self, models: impl IntoIterator<Item = &'a String>, placement: &Placement) -> bool {
        models.into_iter().any(|model| *model == self.model)
            && self.policies.iter().all(|policy| placement.satisfies(policy))
    }
}

pub struct Claim {
    pub worker: Uuid,
    pub placement: Placement,
    pub assign: oneshot::Sender<Assignment>,
}

pub enum Holder {
    Awaited(oneshot::Sender<Claim>),
    Worker(Uuid),
}

struct Approval {
    topic: String,
    settled: oneshot::Sender<()>,
}

#[derive(Clone, Copy)]
pub enum Access {
    Worker,
    Tools,
}

pub struct Lease {
    pub requirements: Requirements,
    pub holder: Holder,
    pub line: Line,
    pub revoked: CancellationToken,
    token: SecretString,
    tools_token: SecretString,
    approval: Option<Approval>,
}

pub struct Leased {
    pub token: SecretString,
    pub tools_token: SecretString,
    pub files: Arc<WorkerFiles>,
    pub revoked: CancellationToken,
    pub claimed: oneshot::Receiver<Claim>,
    pub inbox: mpsc::Receiver<Message>,
}

impl Lease {
    pub fn open(requirements: Requirements, budget: TransferBudget) -> (Self, Leased) {
        let (token, tools_token) = (issue_token(), issue_token());
        let revoked = CancellationToken::new();
        let files = Arc::new(WorkerFiles::new(budget, revoked.clone()));
        let (claim, claimed) = oneshot::channel();
        let (sender, inbox) = mpsc::channel(INBOX_LIMIT);
        let lease = Self {
            requirements,
            holder: Holder::Awaited(claim),
            line: Line { inbox: sender, files: files.clone() },
            revoked: revoked.clone(),
            token: token.clone(),
            tools_token: tools_token.clone(),
            approval: None,
        };

        (lease, Leased { token, tools_token, files, revoked, claimed, inbox })
    }

    pub fn admits(&self, credential: &Credential, access: Access) -> bool {
        let token = match access {
            Access::Worker => &self.token,
            Access::Tools => &self.tools_token,
        };

        !self.revoked.is_cancelled() && credential.matches(token)
    }

    pub fn is_held_by(&self, identifier: Uuid) -> bool {
        matches!(self.holder, Holder::Worker(worker) if worker == identifier)
    }

    pub fn blocks_shutdown(&self, resumable: bool) -> bool {
        matches!(self.holder, Holder::Worker(_)) && !(resumable && self.approval.is_some())
    }

    pub fn wait_for_approval(&mut self, topic: String) -> oneshot::Receiver<()> {
        let (settled, wait) = oneshot::channel();
        self.approval = Some(Approval { topic, settled });
        wait
    }

    pub fn settle_approval(&mut self, topic: &str) {
        if let Some(approval) = self.approval.take_if(|approval| approval.topic == topic) {
            let _ = approval.settled.send(());
        }
    }
}

#[derive(Clone)]
pub struct Line {
    pub files: Arc<WorkerFiles>,
    inbox: mpsc::Sender<Message>,
}

impl Line {
    pub async fn report(&self, event: RuntimeEvent) -> Result<Receipt> {
        self.deliver(|reply| Message::Event(event, reply)).await
    }

    pub async fn call(&self, request: McpRequest) -> Result<Option<McpResponse>> {
        self.deliver(|reply| Message::Call(request, reply)).await
    }

    async fn deliver<T>(&self, message: impl FnOnce(Reply<T>) -> Message) -> Result<T> {
        let (reply, answer) = oneshot::channel();

        self.inbox.try_send(message(reply)).map_err(|refused| match refused {
            TrySendError::Full(_) => WorkerError::LeaseBusy,
            TrySendError::Closed(_) => WorkerError::LeaseClosed,
        })?;

        Ok(answer.await.map_err(|_| WorkerError::LeaseClosed)??)
    }
}
