use std::collections::HashMap;
use std::env::{home_dir, var_os};
use std::fs;
use std::io::{Error as IoError, ErrorKind};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::errors::{AdapterError, Result};

const PREFIX: &str = "acp-";

#[derive(Clone)]
pub struct Session {
    pub bot: String,
    pub cancellation: CancellationToken,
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
        self.lock().insert(id.to_owned(), Session { bot, cancellation: CancellationToken::new() });
    }

    pub fn find(&self, id: Option<&Value>) -> Option<Session> {
        self.lock().get(id?.as_str()?).cloned()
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
