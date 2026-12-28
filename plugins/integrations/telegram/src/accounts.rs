use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use chrono::{TimeDelta, Utc};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tanuki_plugin::Core;
use url::Url;
use uuid::Uuid;

use crate::errors::{Result, TelegramError};
use crate::events::{
    Event, TelegramAccountLinked, TelegramAccountUnlinked, TelegramLinkRequested, TelegramMessageRequested,
    key_of,
};
use crate::models::{Account, ConnectedBot};
use crate::queries;
use crate::schema::{TelegramAccountListItem, TelegramBotListItem, TelegramDetail, TelegramLinkDetail};

const LINK_LIFETIME: TimeDelta = TimeDelta::minutes(15);
const LINKED: &str = "Your Telegram account is linked. What can I do for you?";
const EXPIRED: &str = "This link has expired. Create a new one under Telegram in Tanuki.";

pub struct Accounts {
    pub db: PgPool,
    pub core: Core,
}

impl Accounts {
    pub async fn read(&self, user_id: Uuid) -> Result<TelegramDetail> {
        let connected = queries::list_bots(&self.db).await?;
        let mut bots = Vec::new();

        for bot in self.core.list_bots(Some(user_id)).await? {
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

        let accounts = queries::list_accounts(&self.db, user_id).await?;
        Ok(TelegramDetail { bots, accounts: accounts.into_iter().map(Account::list_item).collect() })
    }

    pub async fn create_link(&self, user_id: Uuid, bot_id: Uuid) -> Result<TelegramLinkDetail> {
        let connected = queries::find_bot(&self.db, bot_id).await?;
        let username = connected.and_then(|connected| connected.username);
        let username = username.ok_or(TelegramError::Disconnected)?;
        let code = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let expires_at = Utc::now() + LINK_LIFETIME;
        let url = Url::parse_with_params(&format!("https://t.me/{username}"), [("start", &code)])?;

        queries::update_link(&self.db, user_id, &digest(&code), expires_at).await?;
        Ok(TelegramLinkDetail { url: url.into(), expires_at })
    }

    pub async fn link(&self, request: TelegramLinkRequested, operation_id: Uuid) -> Result {
        let mut transaction = self.db.begin().await?;
        let mut events = Vec::new();
        let mut text = EXPIRED;

        if let Some(user_id) = queries::delete_link(&mut *transaction, &request.digest).await? {
            let TelegramLinkRequested { telegram_id, name, .. } = &request;
            let (telegram_id, name) = (*telegram_id, name.clone());
            let account = Account { telegram_id, user_id, name: name.clone(), linked_at: Utc::now() };
            queries::update_account(&mut *transaction, &account).await?;

            let linked = TelegramAccountLinked { user_id, telegram_id, name };
            events.push(linked.keyed(key_of::<TelegramAccountLinked>(operation_id))?);
            text = LINKED;
        }

        let answer = TelegramMessageRequested { place: request.place, text: text.to_owned() };
        events.push(answer.keyed(key_of::<TelegramMessageRequested>(operation_id))?);

        self.core.emit(events).await?;
        Ok(transaction.commit().await?)
    }

    pub async fn unlink(&self, user_id: Uuid, telegram_id: i64) -> Result {
        let mut transaction = self.db.begin().await?;

        if !queries::delete_account(&mut *transaction, user_id, telegram_id).await? {
            return Err(TelegramError::AccountMissing);
        }

        self.core.emit(vec![TelegramAccountUnlinked { user_id, telegram_id }.event()?]).await?;
        Ok(transaction.commit().await?)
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
