use std::sync::Arc;

use secrecy::SecretString;
use tanuki::prelude::*;
use tanuki::protocol::{Assignment, Receipt, RuntimeEvent};
use tanuki::schema::mcp::{McpRequest, McpResponse};
use tanuki::services::Computer;
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::credential::{Credential, issue_token};
use crate::errors::WorkerError;

const INBOX_LIMIT: usize = 32;

pub type Reply<T> = oneshot::Sender<Result<T, WorkerError>>;

pub enum Message {
    Event(RuntimeEvent, Reply<Receipt>),
    Call(McpRequest, Reply<Option<McpResponse>>),
}

pub struct Requirements {
    pub model: String,
    pub person: Option<Uuid>,
    pub computer: Option<Arc<dyn Computer>>,
}

pub struct Claim {
    pub worker: Uuid,
    pub assign: oneshot::Sender<Assignment>,
}

pub enum Holder {
    Awaited { claim: oneshot::Sender<Claim>, announced: bool },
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
    pub revoked: CancellationToken,
    pub claimed: oneshot::Receiver<Claim>,
    pub inbox: mpsc::Receiver<Message>,
}

impl Lease {
    pub fn open(requirements: Requirements) -> (Self, Leased) {
        let (token, tools_token) = (issue_token(), issue_token());
        let revoked = CancellationToken::new();
        let (claim, claimed) = oneshot::channel();
        let (sender, inbox) = mpsc::channel(INBOX_LIMIT);
        let lease = Self {
            line: Line { inbox: sender, computer: requirements.computer.clone() },
            requirements,
            holder: Holder::Awaited { claim, announced: false },
            revoked: revoked.clone(),
            token: token.clone(),
            tools_token: tools_token.clone(),
            approval: None,
        };

        (lease, Leased { token, tools_token, revoked, claimed, inbox })
    }

    pub fn announce(&mut self) {
        if let Holder::Awaited { announced, .. } = &mut self.holder {
            *announced = true;
        }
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
    pub computer: Option<Arc<dyn Computer>>,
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
