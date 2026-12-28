use chrono::{SubsecRound, TimeDelta, Utc};
use sha2::{Digest, Sha256};
use tanuki_plugin::protocol::{PluginEvent, PluginUser};
use uuid::Uuid;

use crate::connector::Connector;
use crate::errors::{MessageError, Result};
use crate::events::{
    Event, ImessageAccountLinked, ImessageAccountUnlinked, ImessageLinkRequested, ImessageRequested,
};
use crate::models::Account;
use crate::queries;
use crate::schema::{
    Handle, ImessageAccountListItem, ImessageBotListItem, ImessageDetail, ImessageLinkDetail,
};

const LINK_LIFETIME: TimeDelta = TimeDelta::minutes(15);
const LINKED: &str = "This number is linked to your Tanuki account. What can I do for you?";
const EXPIRED: &str = "This code has expired. Create a new one under iMessage in Tanuki.";

pub struct Accounts {
    pub connector: Connector,
}

impl Accounts {
    pub async fn read(&self, user: &PluginUser) -> Result<ImessageDetail> {
        let Connector { db, core, .. } = &self.connector;
        let connected = queries::list_bots(db).await?;
        let mut bots = Vec::new();

        for bot in core.list_bots(Some(user.id)).await? {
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

        let accounts = queries::list_accounts(db, user.id).await?;
        Ok(ImessageDetail { bots, accounts: accounts.into_iter().map(Account::list_item).collect() })
    }

    pub async fn create_link(
        &self,
        user: &PluginUser,
        bot_id: Uuid,
        handle: &Handle,
    ) -> Result<ImessageLinkDetail> {
        let project = self.connector.require_project(bot_id).await?;
        let number = self.connector.api.assign_line(&project, handle.as_str()).await?;
        let code = hex::encode(rand::random::<[u8; 16]>());
        let expires_at = Utc::now().trunc_subsecs(6) + LINK_LIFETIME;

        queries::update_link(&self.connector.db, user.id, &digest(&code), expires_at).await?;
        Ok(ImessageLinkDetail { number, text: format!("Link my Tanuki account: {code}"), expires_at })
    }

    pub async fn link(
        &self,
        request: &ImessageLinkRequested,
        operation_id: Uuid,
    ) -> Result<Vec<PluginEvent>> {
        let answer = |text: &str| {
            let answer = ImessageRequested { place: request.place.clone(), text: text.to_owned() };
            answer.keyed(format!("{}:{operation_id}", ImessageRequested::NAME))
        };
        let mut transaction = self.connector.db.begin().await?;
        let Some(user_id) = queries::delete_link(&mut *transaction, &request.digest).await? else {
            return Ok(vec![answer(EXPIRED)]);
        };

        let account = Account { handle: request.handle.clone(), user_id, linked_at: Utc::now() };
        queries::update_account(&mut *transaction, &account).await?;

        let linked = ImessageAccountLinked { user_id, handle: account.handle };
        let linked = linked.keyed(format!("{}:{operation_id}", ImessageAccountLinked::NAME));
        self.connector.core.emit(vec![linked, answer(LINKED)]).await?;

        transaction.commit().await?;
        Ok(Vec::new())
    }

    pub async fn unlink(&self, user: &PluginUser, handle: &str) -> Result {
        let mut transaction = self.connector.db.begin().await?;

        if !queries::delete_account(&mut *transaction, user.id, handle).await? {
            return Err(MessageError::AccountMissing.into());
        }

        let unlinked = ImessageAccountUnlinked { user_id: user.id, handle: handle.to_owned() };
        self.connector.core.emit(vec![unlinked.draft()]).await?;
        Ok(transaction.commit().await?)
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
