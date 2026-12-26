use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use tanuki_protocol::{LARGEST_PASSED_MESSAGE, MachineName};
use tokio::io::{AsyncReadExt, AsyncWriteExt, split};
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until};

use crate::Connection;
use crate::error::{AdapterError, Result};

const MOST_PASSAGES: usize = 128;
const MOST_PASSAGES_EACH: usize = 16;
const IDLE_LIMIT: Duration = Duration::from_secs(300);
const PIECE: usize = LARGEST_PASSED_MESSAGE / 2;

#[derive(Default)]
pub struct Passages(Arc<Mutex<BTreeMap<MachineName, usize>>>);

pub struct Place {
    passages: Arc<Mutex<BTreeMap<MachineName, usize>>>,
    name: MachineName,
}

impl Passages {
    pub fn enter(&self, name: &MachineName) -> Result<Place> {
        let mut open = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let each = open.get(name).copied().unwrap_or_default();

        if each >= MOST_PASSAGES_EACH || open.values().sum::<usize>() >= MOST_PASSAGES {
            return Err(AdapterError::TooMany("too many connections to computers are open".to_owned()));
        }

        open.insert(name.clone(), each + 1);
        Ok(Place { passages: self.0.clone(), name: name.clone() })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = self.passages.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(each) = open.get_mut(&self.name) {
            *each -= 1;
            if *each == 0 {
                open.remove(&self.name);
            }
        }
    }
}

pub async fn pass(core: WebSocket, computer: Box<dyn Connection>) {
    let (mut to_core, mut from_core) = core.split();
    let (mut from_computer, mut to_computer) = split(computer);
    let used = watch::Sender::new(Instant::now());

    let up = async {
        while let Some(Ok(message)) = from_core.next().await {
            match message {
                Message::Binary(piece) => {
                    used.send_replace(Instant::now());
                    if to_computer.write_all(&piece).await.is_err() {
                        break;
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {}
                Message::Text(_) | Message::Close(_) => break,
            }
        }
    };
    let down = async {
        let mut piece = vec![0; PIECE];

        while let Ok(size @ 1..) = from_computer.read(&mut piece).await {
            used.send_replace(Instant::now());
            if to_core.send(Message::Binary(Bytes::copy_from_slice(&piece[..size]))).await.is_err() {
                break;
            }
        }
    };
    let idle = async {
        loop {
            let ends = *used.borrow() + IDLE_LIMIT;
            if ends <= Instant::now() {
                break;
            }
            sleep_until(ends).await;
        }
    };

    tokio::select! {
        () = up => {}
        () = down => {}
        () = idle => {}
    }
}
