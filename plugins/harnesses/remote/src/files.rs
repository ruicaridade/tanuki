use std::num::NonZeroUsize;
use std::time::Duration;

use bytes::Bytes;
use tanuki::prelude::*;
use tanuki::protocol::{FileOperation, FileOutcome, FileRequest};
use tanuki::services::{WorkspaceError, WorkspaceFiles};
use tokio::sync::{Mutex, oneshot, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::budget::{Reservation, TransferBudget};
use crate::errors::WorkerError;

pub const FILE_LIMIT: usize = 100_000_000;
pub const POLL_TIMEOUT: Duration = Duration::from_secs(15);
pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);

type Answer = std::result::Result<Bytes, String>;

struct Transfer {
    request: FileRequest,
    content: Bytes,
    answer: Option<oneshot::Sender<Answer>>,
    _reservation: Reservation,
}

impl Transfer {
    fn is_pending(&self) -> bool {
        self.answer.as_ref().is_some_and(|answer| !answer.is_closed())
    }

    fn is(&self, identifier: Uuid, operation: FileOperation) -> bool {
        self.request.identifier == identifier && self.request.operation == operation
    }

    fn settle(&mut self, answer: Answer) {
        if let Some(waiting) = self.answer.take() {
            let _ = waiting.send(answer);
        }
    }
}

pub struct WorkerFiles {
    transfer: watch::Sender<Option<Transfer>>,
    queue: Mutex<()>,
    budget: TransferBudget,
    revoked: CancellationToken,
}

impl WorkerFiles {
    pub fn new(budget: TransferBudget, revoked: CancellationToken) -> Self {
        Self { transfer: watch::Sender::new(None), queue: Mutex::default(), budget, revoked }
    }

    pub async fn next_request(&self, outcome: Option<FileOutcome>) -> Option<FileRequest> {
        if let Some(outcome) = outcome {
            self.settle(outcome);
        }

        let mut transfers = self.transfer.subscribe();
        let pending = transfers.wait_for(|transfer| transfer.as_ref().is_some_and(Transfer::is_pending));
        let transfer = timeout(POLL_TIMEOUT, pending).await.ok()?.ok()?;
        transfer.as_ref().map(|transfer| transfer.request.clone())
    }

    pub fn content(&self, identifier: Uuid) -> Result<Bytes> {
        let transfer = self.transfer.borrow();
        let written = transfer.as_ref().filter(|transfer| transfer.is(identifier, FileOperation::Write));
        Ok(written.ok_or(WorkerError::TransferNotFound)?.content.clone())
    }

    pub fn size_limit(&self, identifier: Uuid) -> Result<usize> {
        let transfer = self.transfer.borrow();
        let expected = transfer.as_ref().filter(|transfer| transfer.is(identifier, FileOperation::Read));
        Ok(expected.ok_or(WorkerError::TransferNotFound)?.request.limit.get())
    }

    pub fn receive(&self, identifier: Uuid, content: Bytes) {
        self.transfer.send_modify(|transfer| {
            if let Some(transfer) = transfer.as_mut().filter(|one| one.is(identifier, FileOperation::Read)) {
                transfer.settle(Ok(content));
            }
        });
    }

    pub async fn write(&self, path: &str, data: &[u8], replace: bool) -> Result {
        if data.len() > FILE_LIMIT {
            return Err(unusable(path, oversized(FILE_LIMIT)));
        }

        let request = FileRequest { replace, ..request(FileOperation::Write, path, FILE_LIMIT) };
        self.ask(request, data).await?;
        Ok(())
    }

    fn settle(&self, outcome: FileOutcome) {
        self.transfer.send_modify(|transfer| {
            let Some(transfer) = transfer.as_mut().filter(|one| one.request.identifier == outcome.identifier)
            else {
                return;
            };

            match outcome.error {
                Some(reason) => transfer.settle(Err(reason)),
                None if transfer.request.operation == FileOperation::Write => {
                    transfer.settle(Ok(Bytes::new()));
                }
                None => {}
            }
        });
    }

    async fn ask(&self, request: FileRequest, data: &[u8]) -> Result<Bytes> {
        let _turn = self.queue.lock().await;
        let path = request.path.clone();

        let answer = tokio::select! {
            biased;
            () = self.revoked.cancelled() => Err("the worker stopped".to_owned()),
            answer = timeout(TRANSFER_TIMEOUT, self.exchange(request, data)) => match answer {
                Ok(answer) => answer?,
                Err(_) => Err("the worker didn't answer in time".to_owned()),
            },
        };

        self.transfer.send_replace(None);
        answer.map_err(|reason| unusable(&path, reason))
    }

    async fn exchange(&self, request: FileRequest, data: &[u8]) -> Result<Answer> {
        let reservation = self.budget.reserve(data.len()).await?;
        let content = Bytes::copy_from_slice(data);
        let (answer, answered) = oneshot::channel();
        let transfer = Transfer { request, content, answer: Some(answer), _reservation: reservation };
        self.transfer.send_replace(Some(transfer));

        Ok(answered.await.map_err(|_| WorkerError::LeaseClosed)?)
    }
}

#[async_trait]
impl WorkspaceFiles for WorkerFiles {
    async fn read(&self, path: &str, limit: usize) -> Result<Vec<u8>> {
        let limit = limit.min(FILE_LIMIT);
        let content = self.ask(request(FileOperation::Read, path, limit), &[]).await?;
        Ok(content.into())
    }

    async fn write(&self, path: &str, data: &[u8]) -> Result {
        self.write(path, data, true).await
    }
}

pub struct KeepingExisting<'a>(pub &'a WorkerFiles);

#[async_trait]
impl WorkspaceFiles for KeepingExisting<'_> {
    async fn read(&self, path: &str, limit: usize) -> Result<Vec<u8>> {
        self.0.read(path, limit).await
    }

    async fn write(&self, path: &str, data: &[u8]) -> Result {
        self.0.write(path, data, false).await
    }
}

fn request(operation: FileOperation, path: &str, limit: usize) -> FileRequest {
    let limit = NonZeroUsize::new(limit).unwrap_or(NonZeroUsize::MIN);

    FileRequest { identifier: Uuid::now_v7(), operation, path: path.to_owned(), limit, replace: true }
}

fn unusable(path: &str, reason: String) -> Error {
    WorkspaceError::File { path: path.to_owned(), reason }.into()
}

fn oversized(limit: usize) -> String {
    format!("it's larger than {limit} bytes")
}
