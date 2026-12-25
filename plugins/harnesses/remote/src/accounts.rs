use tanuki::prelude::*;
use tanuki::protocol::{AccountAction, AccountKind, AccountProgress, AccountReply, AccountTask};
use tanuki::services::Access;

use crate::errors::AccountError;
use crate::events::AccountUpdated;
use crate::models::{Account, AccountState};
use crate::queries;
use crate::schema::{AccountDetail, AccountStatus, SignInDetail};

const PROBLEM_LIMIT: usize = 500;
const KEPT: &str = "The login may still be on the worker. I'm trying to erase it again.";
const LOST: &str = "The worker stopped before this was finished. Please try again.";

#[derive(Service)]
pub struct Accounts {
    events: EventSink,
    access: Dep<dyn Access>,
}

impl Accounts {
    fn db(&self) -> &Db {
        self.events.db()
    }

    pub async fn detail(
        &self,
        runtime: &str,
        bot: &Bot,
        user: &User,
        kind: Option<AccountKind>,
    ) -> Result<AccountDetail> {
        let account = queries::find_account(self.db(), runtime, bot.id).await?;
        let can_edit = self.access.allows(bot, Some(user.id), BotAccessLevel::Owner).await?;
        let status = account.as_ref().map_or(AccountStatus::SignedOut, status);
        let changed_at = account.as_ref().map(|account| account.changed_at);
        let own = account.filter(|_| can_edit);

        Ok(AccountDetail {
            kind,
            status,
            changed_at,
            problem: own.as_ref().and_then(problem),
            sign_in: own.filter(Account::is_signing_in).and_then(|account| {
                Some(SignInDetail { link: account.link?, code: account.code, wants_code: account.wants_code })
            }),
            can_edit,
        })
    }

    pub async fn sign_in(
        &self,
        runtime: &str,
        bot_id: Uuid,
        kind: Option<AccountKind>,
        method: &str,
    ) -> Result {
        if !kind.is_some_and(|kind| kind.offers(method)) {
            return Err(AccountError::NotOffered.into());
        }

        queries::lock_account(self.db(), runtime, bot_id).await?;
        let account = queries::find_account(self.db(), runtime, bot_id).await?;

        if account.is_some_and(|account| account.state != AccountState::Failed && !account.is_abandoned()) {
            return Err(AccountError::Busy.into());
        }

        queries::save_request(self.db(), runtime, bot_id, Some(method)).await
    }

    pub async fn answer(&self, runtime: &str, bot_id: Uuid, code: &str) -> Result {
        let account = queries::find_account(self.db(), runtime, bot_id).await?;
        let waiting = account.filter(|account| account.is_signing_in() && account.wants_code);
        let waiting = waiting.ok_or(AccountError::NoCodeWanted)?;

        if !queries::update_answer(self.db(), waiting.id, code).await? {
            return Err(AccountError::NoCodeWanted.into());
        }
        Ok(())
    }

    pub async fn sign_out(&self, runtime: &str, bot_id: Uuid) -> Result {
        queries::lock_account(self.db(), runtime, bot_id).await?;

        if queries::find_account(self.db(), runtime, bot_id).await?.is_some() {
            queries::save_request(self.db(), runtime, bot_id, None).await?;
            self.announce(runtime, bot_id, false).await?;
        }

        Ok(())
    }

    pub async fn claim(&self, runtime: &str) -> Result<Option<AccountTask>> {
        let claimed = queries::claim_request(self.db(), runtime).await?;

        Ok(claimed.map(|account| AccountTask {
            id: account.id,
            bot: account.bot_id,
            action: account.method.map_or(AccountAction::SignOut, |method| AccountAction::SignIn { method }),
        }))
    }

    pub async fn follow(&self, runtime: &str, id: Uuid, progress: &AccountProgress) -> Result<AccountReply> {
        let account = queries::find_working(self.db(), runtime, id).await?;
        let account = account.ok_or(AccountError::Cancelled)?;
        let signs_in = account.method.is_some();

        match progress {
            AccountProgress::Working { step } => {
                let step = step.as_ref();
                let code = queries::update_step(self.db(), id, step).await?;
                return Ok(AccountReply { code });
            }
            AccountProgress::Done if signs_in => {
                queries::update_finished(self.db(), id, AccountState::SignedIn, None).await?;
                self.announce(runtime, account.bot_id, true).await?;
            }
            AccountProgress::Done => queries::delete_account(self.db(), id).await?,
            AccountProgress::Failed { .. } if !signs_in => {
                queries::update_problem(self.db(), id, KEPT).await?;
            }
            AccountProgress::Failed { reason } => {
                let reason: String = reason.chars().take(PROBLEM_LIMIT).collect();
                queries::update_finished(self.db(), id, AccountState::Failed, Some(&reason)).await?;
            }
        }

        Ok(AccountReply::default())
    }

    async fn announce(&self, runtime: &str, bot_id: Uuid, signed_in: bool) -> Result {
        self.events.emit(AccountUpdated { bot_id, runtime: runtime.to_owned(), signed_in }).await?;
        Ok(())
    }
}

fn status(account: &Account) -> AccountStatus {
    let signs_in = account.method.is_some();

    match account.state {
        AccountState::SignedIn => AccountStatus::SignedIn,
        AccountState::Requested | AccountState::Working if !signs_in => AccountStatus::SigningOut,
        AccountState::Requested | AccountState::Working if !account.is_abandoned() => {
            AccountStatus::SigningIn
        }
        AccountState::Requested | AccountState::Working | AccountState::Failed => AccountStatus::SignedOut,
    }
}

fn problem(account: &Account) -> Option<String> {
    if account.is_abandoned() { Some(LOST.to_owned()) } else { account.problem.clone() }
}
