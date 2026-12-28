use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tanuki_adapter::protocol::COMPUTER_PORT;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpStream, UnixListener, UnixStream};
use tokio::time::timeout;
use tracing::warn;

use super::Gateway;
use crate::place::Place;

const LONGEST_LINE: usize = 1024;
const ASKING_LIMIT: Duration = Duration::from_secs(5);
const CONNECT_LIMIT: Duration = Duration::from_secs(3);
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GatewayRequest {
    Refresh,
    Pass { place: Place },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GatewayAnswer {
    Done,
    Refused(String),
}

pub async fn ask(socket: &Path, request: GatewayRequest) -> io::Result<UnixStream> {
    timeout(ASKING_LIMIT, async {
        let mut stream = UnixStream::connect(socket).await?;
        write_line(&mut stream, &request).await?;

        match serde_json::from_slice(&read_line(&mut stream).await?)? {
            GatewayAnswer::Done => Ok(stream),
            GatewayAnswer::Refused(reason) => Err(io::Error::other(reason)),
        }
    })
    .await?
}

pub async fn accept(gateway: Arc<Gateway>, socket: &Path) -> io::Result<()> {
    match fs::remove_file(socket).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = UnixListener::bind(socket)?;

    loop {
        match listener.accept().await {
            Ok((stream, _)) => drop(tokio::spawn(answer(gateway.clone(), stream))),
            Err(error) => {
                warn!(%error, "a connection couldn't be accepted");
                tokio::time::sleep(PAUSE).await;
            }
        }
    }
}

async fn answer(gateway: Arc<Gateway>, mut stream: UnixStream) {
    let Ok(Ok(line)) = timeout(ASKING_LIMIT, read_line(&mut stream)).await else { return };
    let handled = match serde_json::from_slice(&line) {
        Ok(GatewayRequest::Refresh) => gateway.refresh().await.map(|()| None),
        Ok(GatewayRequest::Pass { place }) => connect(place).await.map(Some),
        Err(error) => Err(error.into()),
    };
    let reply = match &handled {
        Ok(_) => GatewayAnswer::Done,
        Err(error) => GatewayAnswer::Refused(error.to_string()),
    };

    if write_line(&mut stream, &reply).await.is_ok()
        && let Ok(Some(mut computer)) = handled
    {
        copy_bidirectional(&mut stream, &mut computer).await.ok();
    }
}

async fn connect(place: Place) -> io::Result<TcpStream> {
    let connecting = TcpStream::connect((place.computer(), COMPUTER_PORT));
    let computer = timeout(CONNECT_LIMIT, connecting).await??;
    computer.set_nodelay(true)?;
    Ok(computer)
}

async fn write_line(stream: &mut UnixStream, message: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    stream.write_all(&line).await
}

async fn read_line(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();

    while line.last() != Some(&b'\n') {
        if line.len() >= LONGEST_LINE {
            return Err(io::Error::other("the line is too long"));
        }
        line.push(stream.read_u8().await?);
    }

    Ok(line)
}
