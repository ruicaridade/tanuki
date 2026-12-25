use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use secrecy::ExposeSecret;
use tanuki_protocol::{AccountAction, AccountProgress, AccountReply, AccountTask, AccountWorker, SignInStep};
use tanuki_provider::{Accounts, Provider, SignInError, SignInPage, async_trait};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::channel::{ChannelError, exchange};
use crate::settings::WorkerSettings;

const PAUSE: Duration = Duration::from_secs(2);
const LONGEST_SIGN_IN: Duration = Duration::from_mins(15);

pub struct AccountKeeper {
    pub settings: WorkerSettings,
    pub provider: Arc<dyn Provider>,
    pub client: Client,
    pub worker: AccountWorker,
}

struct Page {
    step: watch::Sender<Option<SignInStep>>,
    code: watch::Sender<Option<String>>,
}

#[async_trait]
impl SignInPage for Page {
    async fn show(&self, step: SignInStep) -> Result<(), SignInError> {
        self.step.send_replace(Some(step));
        Ok(())
    }

    async fn code(&self) -> Result<String, SignInError> {
        let mut code = self.code.subscribe();
        let given = code.wait_for(Option::is_some).await.map_err(|_| SignInError::Closed)?;
        given.clone().ok_or(SignInError::Closed)
    }
}

impl AccountKeeper {
    pub async fn serve(&self, stopping: &CancellationToken) {
        let Some(accounts) = self.provider.accounts() else {
            return;
        };

        let keep = async {
            loop {
                if let Err(error) = self.once(accounts).await {
                    warn!(%error, "an account couldn't be changed");
                }
                sleep(PAUSE).await;
            }
        };
        stopping.run_until_cancelled(keep).await;
    }

    async fn once(&self, accounts: &dyn Accounts) -> Result<(), ChannelError> {
        let Some(task) = self.claim().await? else {
            return Ok(());
        };
        let page = Page { step: watch::Sender::new(None), code: watch::Sender::new(None) };

        let changed = tokio::select! {
            changed = timeout(LONGEST_SIGN_IN, change(accounts, &task, &page)) => changed,
            stopped = self.relay(&task, &page) => return stopped,
        };
        let progress = match changed {
            Ok(Ok(())) => AccountProgress::Done,
            Ok(Err(error)) => AccountProgress::Failed { reason: error.to_string() },
            Err(_) => AccountProgress::Failed { reason: "Nobody finished signing in in time.".to_owned() },
        };

        self.report(&task, &progress).await?;
        Ok(())
    }

    async fn relay(&self, task: &AccountTask, page: &Page) -> Result<(), ChannelError> {
        let mut step = page.step.subscribe();

        loop {
            let shown = step.borrow_and_update().clone();
            let reply = match self.report(task, &AccountProgress::Working { step: shown }).await {
                Err(ChannelError::Refused(StatusCode::NOT_FOUND)) => return Ok(()),
                reply => reply?,
            };

            if reply.code.is_some() {
                page.code.send_replace(reply.code);
            }
            timeout(PAUSE, step.changed()).await.ok();
        }
    }

    async fn claim(&self) -> Result<Option<AccountTask>, ChannelError> {
        let reply = exchange(self.request("claim").json(&self.worker)).await?;
        Ok(reply.map(|reply| serde_json::from_slice(&reply)).transpose()?)
    }

    async fn report(
        &self,
        task: &AccountTask,
        progress: &AccountProgress,
    ) -> Result<AccountReply, ChannelError> {
        let reply = exchange(self.request(&format!("tasks/{}", task.id)).json(progress)).await?;
        Ok(serde_json::from_slice(&reply.unwrap_or_default())?)
    }

    fn request(&self, path: &str) -> reqwest::RequestBuilder {
        self.client
            .post(format!("{}/accounts/{path}", self.settings.endpoint()))
            .bearer_auth(self.settings.token.expose_secret())
    }
}

async fn change(accounts: &dyn Accounts, task: &AccountTask, page: &Page) -> Result<(), SignInError> {
    match &task.action {
        AccountAction::SignIn { method } => accounts.sign_in(task.bot, method, page).await,
        AccountAction::SignOut => accounts.sign_out(task.bot).await,
    }
}
