mod auth;
pub mod client;
pub mod comments;
pub mod documents;
pub mod files;
pub mod presentations;
pub mod spreadsheets;
pub mod watches;

use std::sync::Arc;
use std::time::Duration;

use chrono::TimeDelta;
use reqwest::Client;
use reqwest::redirect::Policy;

use crate::google::auth::{ServiceAccount, Tokens};
use crate::schema::Connection;

pub use crate::google::client::GoogleClient as Google;

const TOKEN_SLACK: TimeDelta = TimeDelta::minutes(2);
const READ_SCOPE: &str = "https://www.googleapis.com/auth/drive.readonly";
const WRITE_SCOPE: &str = "https://www.googleapis.com/auth/drive";

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub api: String,
    pub token: String,
    pub certificates: String,
    pub documents: String,
    pub spreadsheets: String,
    pub presentations: String,
    pub workspace_events: String,
    pub timeout: Duration,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            api: "https://www.googleapis.com".to_owned(),
            token: "https://oauth2.googleapis.com/token".to_owned(),
            certificates: "https://www.googleapis.com/oauth2/v3/certs".to_owned(),
            documents: "https://docs.googleapis.com".to_owned(),
            spreadsheets: "https://sheets.googleapis.com".to_owned(),
            presentations: "https://slides.googleapis.com".to_owned(),
            workspace_events: "https://workspaceevents.googleapis.com".to_owned(),
            timeout: Duration::from_secs(30),
        }
    }
}

impl Endpoints {
    pub fn http(&self) -> Client {
        let http = Client::builder().redirect(Policy::none()).timeout(self.timeout).build();
        http.expect("the platform's certificates can be read")
    }
}

pub struct GoogleClients {
    http: Client,
    endpoints: Arc<Endpoints>,
    tokens: Arc<Tokens>,
}

impl GoogleClients {
    pub fn new(http: Client, endpoints: &Endpoints) -> Self {
        let tokens = Arc::new(Tokens::new(&endpoints.token, TOKEN_SLACK));
        Self { http, endpoints: Arc::new(endpoints.clone()), tokens }
    }

    pub fn open(&self, connection: Connection) -> Google {
        let Connection { id: connection_id, credential, settings, .. } = connection;
        let account = ServiceAccount {
            connection_id,
            credential,
            subject: settings.subject.as_ref().map(ToString::to_string),
            scope: if settings.read_only { READ_SCOPE } else { WRITE_SCOPE },
        };

        Google {
            http: self.http.clone(),
            endpoints: self.endpoints.clone(),
            tokens: self.tokens.clone(),
            account: Arc::new(account),
        }
    }
}
