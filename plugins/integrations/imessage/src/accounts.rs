use chrono::TimeDelta;
use sha2::{Digest, Sha256};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::services::{Access, Bots};

use crate::api::PhotonApi;
use crate::connector::Connector;
use crate::errors::MessageError;
use crate::events::{
    ImessageAccountLinked, ImessageAccountUnlinked, ImessageLinkRequested, ImessageRequested,
};
use crate::models::Account;
use crate::queries;
use crate::schema::{
    Handle, ImessageAccountListItem, ImessageBotListItem, ImessageDetail, ImessageLinkDetail,
};

const LINK_LIFETIME: TimeDelta = TimeDelta::minutes(15);
const LINKED: &str = "This number is linked to your Tanuki account. What can I do for you?";
const EXPIRED: &str = "This code has expired. Create a new one under iMessage in Tanuki.";

#[derive(Service)]
pub struct Accounts {
    db: Db,
    api: Dep<PhotonApi>,
    connector: Dep<Connector>,
    bots: Dep<dyn Bots>,
    access: Dep<dyn Access>,
    events: EventSink,
}

impl Accounts {
    pub async fn read(&self, user: &User) -> Result<ImessageDetail> {
        let connected = queries::list_bots(&self.db).await?;
        let mut bots = Vec::new();

        for bot in self.access.accessible(self.bots.list().await?, Some(user.id)).await? {
            let Some(connected) = connected.iter().find(|connected| connected.bot_id == bot.id) else {
                continue;
            };

            bots.push(ImessageBotListItem {
                name: bot.name,
                display_name: bot.display_name,
                ready: connected.secret_sealed.is_some(),
                problem: connected.problem.clone(),
            });
        }

        let accounts = queries::list_accounts(&self.db, user.id).await?;
        Ok(ImessageDetail { bots, accounts: accounts.into_iter().map(Account::list_item).collect() })
    }

    pub async fn create_link(&self, user: &User, bot: &Bot, handle: &Handle) -> Result<ImessageLinkDetail> {
        let project = self.connector.require_project(bot.id).await?;
        let number = self.api.assign_line(&project, handle.as_str()).await?;
        let code = hex::encode(rand::random::<[u8; 16]>());
        let expires_at = utc_now() + LINK_LIFETIME;

        queries::update_link(&self.db, user.id, &digest(&code), expires_at).await?;
        Ok(ImessageLinkDetail { number, text: format!("Link my Tanuki account: {code}"), expires_at })
    }

    pub async fn link(&self, request: &ImessageLinkRequested) -> Result {
        let Some(user_id) = queries::delete_link(&self.db, &request.digest).await? else {
            return self.answer(request, EXPIRED).await;
        };

        let handle = request.handle.clone();
        let account = Account { handle: handle.clone(), user_id, linked_at: utc_now() };
        queries::update_account(&self.db, &account).await?;

        self.events.emit(ImessageAccountLinked { user_id, handle }).await?;
        self.answer(request, LINKED).await
    }

    pub async fn unlink(&self, user: &User, handle: &str) -> Result {
        if !queries::delete_account(&self.db, user.id, handle).await? {
            return Err(MessageError::AccountMissing.into());
        }

        let unlinked = ImessageAccountUnlinked { user_id: user.id, handle: handle.to_owned() };
        self.events.emit(unlinked).await?;
        Ok(())
    }

    async fn answer(&self, request: &ImessageLinkRequested, text: &str) -> Result {
        let answer = ImessageRequested { place: request.place.clone(), text: text.to_owned() };
        self.events.emit(answer).await?;
        Ok(())
    }
}

impl Account {
    fn list_item(self) -> ImessageAccountListItem {
        ImessageAccountListItem { handle: self.handle, linked_at: self.linked_at }
    }
}

pub fn digest(code: &str) -> String {
    hex::encode(Sha256::digest(code))
}
