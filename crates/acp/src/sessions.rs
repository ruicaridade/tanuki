use std::collections::HashMap;
use std::env::{home_dir, var_os};
use std::fs;
use std::io::{Error as IoError, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tokio_util::sync::{CancellationToken, DropGuard};
use uuid::Uuid;

use crate::errors::{AdapterError, Result};

const PREFIX: &str = "acp-";

struct Session {
    bot: String,
    cancellation: CancellationToken,
    latest: CancellationToken,
}

pub struct Place {
    pub session_id: String,
    pub bot: String,
    pub cancellation: CancellationToken,
    pub previous: CancellationToken,
    _finished: DropGuard,
}

pub struct Sessions {
    folder: PathBuf,
    open: Mutex<HashMap<String, Session>>,
}

impl Sessions {
    pub fn new() -> Result<Self> {
        let state = var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
        let state = state.or_else(|| Some(home_dir()?.join(".local/state")));
        let state = state.ok_or_else(|| IoError::new(ErrorKind::NotFound, "there is no home folder"))?;
        Ok(Self { folder: state.join("tanuki-acp"), open: Mutex::default() })
    }

    pub fn create(&self, bot: String) -> String {
        let id = format!("{PREFIX}{}", Uuid::now_v7().simple());
        self.open(&id, bot);
        id
    }

    pub fn open(&self, id: &str, bot: String) {
        let latest = CancellationToken::new();
        latest.cancel();
        let session = Session { bot, cancellation: CancellationToken::new(), latest };
        self.lock().entry(id.to_owned()).or_insert(session);
    }

    pub fn is_busy(&self, id: &str) -> bool {
        self.lock().get(id).is_some_and(|session| !session.latest.is_cancelled())
    }

    pub fn queue(&self, id: Option<&Value>) -> Option<Place> {
        let session_id = id?.as_str()?;
        let mut open = self.lock();
        let session = open.get_mut(session_id)?;
        let finished = CancellationToken::new();

        Some(Place {
            session_id: session_id.to_owned(),
            bot: session.bot.clone(),
            cancellation: session.cancellation.clone(),
            previous: std::mem::replace(&mut session.latest, finished.clone()),
            _finished: finished.drop_guard(),
        })
    }

    pub async fn close(&self, id: &str) {
        self.cancel(id);
        let closed = self.lock().remove(id);

        if let Some(session) = closed {
            session.latest.cancelled().await;
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(session) = self.lock().get_mut(id) {
            std::mem::take(&mut session.cancellation).cancel();
        }
    }

    pub fn choose_bot(&self, id: &str, bot: &str) -> Result<()> {
        self.lock().get_mut(id).ok_or_else(|| AdapterError::UnknownSession(id.to_owned()))?.bot =
            bot.to_owned();
        self.remember(id, bot)
    }

    pub fn remember(&self, id: &str, bot: &str) -> Result<()> {
        fs::create_dir_all(&self.folder)?;
        Ok(fs::write(self.folder.join(id), bot)?)
    }

    pub fn recall(&self, id: &str) -> Result<String> {
        let ours = id.strip_prefix(PREFIX).is_some_and(|rest| Uuid::try_parse(rest).is_ok());

        if !ours {
            return Err(AdapterError::UnknownSession(id.to_owned()));
        }

        match fs::read_to_string(self.folder.join(id)) {
            Ok(bot) => Ok(bot),
            Err(error) if error.kind() == ErrorKind::NotFound => {
                Err(AdapterError::UnknownSession(id.to_owned()))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Session>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
