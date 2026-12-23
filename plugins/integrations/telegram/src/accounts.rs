use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use chrono::TimeDelta;
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots};
use url::Url;

use crate::errors::TelegramError;
use crate::events::{
    TelegramAccountLinked, TelegramAccountUnlinked, TelegramLinkRequested, TelegramMessageRequested,
};
use crate::models::{Account, ConnectedBot};
use crate::queries;
use crate::schema::{TelegramAccountListItem, TelegramBotListItem, TelegramDetail, TelegramLinkDetail};

const LINK_LIFETIME: TimeDelta = TimeDelta::minutes(15);
const LINKED: &str = "Your Telegram account is linked. What can I do for you?";
const EXPIRED: &str = "This link has expired. Create a new one under Telegram in Tanuki.";

#[derive(Service)]
pub struct Accounts {
    db: Db,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    events: EventSink,
}

impl Accounts {
    pub async fn read(&self, user: &User) -> Result<TelegramDetail> {
        let connected = queries::list_bots(&self.db).await?;
        let mut bots = Vec::new();

        for bot in self.access.accessible(self.bots.list().await?, Some(user.id)).await? {
            let Some(ConnectedBot { username, problem, .. }) =
                connected.iter().find(|connected| connected.bot_id == bot.id)
            else {
                continue;
            };

            bots.push(TelegramBotListItem {
                name: bot.name,
                display_name: bot.display_name,
                username: username.clone(),
                problem: problem.clone(),
            });
        }

        let accounts = queries::list_accounts(&self.db, user.id).await?;
        Ok(TelegramDetail { bots, accounts: accounts.into_iter().map(Account::list_item).collect() })
    }

    pub async fn create_link(&self, user: &User, bot: &Bot) -> Result<TelegramLinkDetail> {
        let connected = queries::find_bot(&self.db, bot.id).await?;
        let username = connected.and_then(|connected| connected.username);
        let username = username.ok_or(TelegramError::Disconnected)?;
        let code = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let expires_at = utc_now() + LINK_LIFETIME;
        let url = Url::parse_with_params(&format!("https://t.me/{username}"), [("start", &code)])?;

        queries::update_link(&self.db, user.id, &digest(&code), expires_at).await?;
        Ok(TelegramLinkDetail { url: url.into(), expires_at })
    }

    pub async fn link(&self, request: &TelegramLinkRequested) -> Result {
        let Some(user_id) = queries::delete_link(&self.db, &request.digest).await? else {
            return self.answer(request, EXPIRED).await;
        };

        let (telegram_id, name) = (request.telegram_id, request.name.clone());
        let account = Account { telegram_id, user_id, name: name.clone(), linked_at: utc_now() };
        queries::update_account(&self.db, &account).await?;

        self.events.emit(TelegramAccountLinked { user_id, telegram_id, name }).await?;
        self.answer(request, LINKED).await
    }

    pub async fn unlink(&self, user: &User, telegram_id: i64) -> Result {
        if !queries::delete_account(&self.db, user.id, telegram_id).await? {
            return Err(TelegramError::AccountMissing.into());
        }

        self.events.emit(TelegramAccountUnlinked { user_id: user.id, telegram_id }).await?;
        Ok(())
    }

    async fn answer(&self, request: &TelegramLinkRequested, text: &str) -> Result {
        let answer = TelegramMessageRequested { place: request.place.clone(), text: text.to_owned() };
        self.events.emit(answer).await?;
        Ok(())
    }
}

impl Account {
    fn list_item(self) -> TelegramAccountListItem {
        TelegramAccountListItem {
            telegram_id: self.telegram_id.to_string(),
            name: self.name,
            linked_at: self.linked_at,
        }
    }
}

pub fn digest(code: &str) -> String {
    hex::encode(Sha256::digest(code))
}
