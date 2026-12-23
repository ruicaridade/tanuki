use std::sync::Arc;
use std::time::Duration;

use reqwest::Method;
use tanuki_protocol::{FileOperation, FileOutcome, FileRequest, Progress};
use tokio::time::sleep;
use tokio_util::task::AbortOnDropHandle;
use tracing::warn;

use crate::channel::{Channel, ChannelError, exchange};
use crate::files::{FileError, WorkspaceFiles};

const PAUSE: Duration = Duration::from_secs(2);

pub struct Shared {
    pub instructions: String,
    _server: Option<AbortOnDropHandle<()>>,
}

pub async fn share(
    channel: &Channel,
    files: Option<Arc<dyn WorkspaceFiles>>,
) -> Result<Shared, ChannelError> {
    let instructions = channel.assignment().instructions.clone();
    let Some(files) = files else {
        return Ok(Shared {
            instructions,
            _server: None,
        });
    };

    let server = AbortOnDropHandle::new(tokio::spawn(serve(channel.clone(), files)));
    let extra = channel.send(Progress::Ready).await?.instructions;

    Ok(Shared {
        instructions: [Some(instructions), extra]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n\n"),
        _server: Some(server),
    })
}

async fn serve(channel: Channel, files: Arc<dyn WorkspaceFiles>) {
    let mut outcome = None;

    loop {
        if let Err(error) = step(&channel, files.as_ref(), &mut outcome).await {
            warn!(%error, "a workspace file request failed");
            sleep(PAUSE).await;
        }
    }
}

async fn step(
    channel: &Channel,
    files: &dyn WorkspaceFiles,
    outcome: &mut Option<FileOutcome>,
) -> Result<(), ChannelError> {
    let request = next(channel, outcome.as_ref()).await?;
    *outcome = None;

    if let Some(request) = request {
        *outcome = Some(answer(channel, files, request).await?);
    }

    Ok(())
}

async fn next(channel: &Channel, outcome: Option<&FileOutcome>) -> Result<Option<FileRequest>, ChannelError> {
    let mut poll = channel.request(Method::POST, "files");
    if let Some(outcome) = outcome {
        poll = poll.json(outcome);
    }

    match exchange(poll).await? {
        Some(request) => Ok(Some(serde_json::from_slice(&request)?)),
        None => Ok(None),
    }
}

async fn answer(
    channel: &Channel,
    files: &dyn WorkspaceFiles,
    request: FileRequest,
) -> Result<FileOutcome, ChannelError> {
    let error = match transfer(channel, files, &request).await {
        Ok(()) => None,
        Err(TransferError::File(error)) => Some(error.to_string()),
        Err(TransferError::Channel(ChannelError::Refused(status))) => Some(format!(
            "the transfer was refused with status {}",
            status.as_u16()
        )),
        Err(TransferError::Channel(error)) => return Err(error),
    };

    Ok(FileOutcome {
        identifier: request.identifier,
        error,
    })
}

enum TransferError {
    File(FileError),
    Channel(ChannelError),
}

impl From<FileError> for TransferError {
    fn from(error: FileError) -> Self {
        Self::File(error)
    }
}

impl From<ChannelError> for TransferError {
    fn from(error: ChannelError) -> Self {
        Self::Channel(error)
    }
}

async fn transfer(
    channel: &Channel,
    files: &dyn WorkspaceFiles,
    request: &FileRequest,
) -> Result<(), TransferError> {
    let link = format!("files/{}", request.identifier);

    match request.operation {
        FileOperation::Read => {
            let content = files.read(&request.path, request.limit).await?;
            exchange(channel.request(Method::PUT, &link).body(content)).await?;
        }
        FileOperation::Write => {
            if request.replace || !files.exists(&request.path).await? {
                let content = exchange(channel.request(Method::GET, &link)).await?;
                files.write(&request.path, content.unwrap_or_default()).await?;
            }
        }
    }

    Ok(())
}
