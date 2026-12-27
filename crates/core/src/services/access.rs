use std::collections::HashMap;

use tanuki::models::User;
use tanuki::prelude::*;
use tanuki::schema::access::BotGrantListItem;
use tanuki::services::{Access, Identities};

use crate::queries::{access as queries, bot as bots, user as users};
use crate::services::bot::BotError;

#[derive(Debug, thiserror::Error, Failure)]
pub enum AccessError {
    #[error("{email} has {held} access to bot '{bot}', and {needed} is needed: {}", ask(owners))]
    #[failure(status = FORBIDDEN, name = "BotAccessDeniedError")]
    Denied { email: String, held: BotAccessLevel, bot: String, needed: BotAccessLevel, owners: Vec<String> },
    #[error("{email} has no access to bot '{bot}' to take away")]
    #[failure(status = NOT_FOUND, name = "BotGrantNotFoundError")]
    GrantNotFound { bot: String, email: String },
    #[error(
        "{email} is the last owner of bot '{bot}'; make someone else an owner first, or ask a Tanuki admin"
    )]
    #[failure(status = CONFLICT, name = "BotGrantLastOwnerError")]
    LastOwner { bot: String, email: String },
}

fn open_level(bot: &Bot) -> Option<BotAccessLevel> {
    bot.open_to_everyone.then_some(BotAccessLevel::Use)
}

fn ask(owners: &[String]) -> String {
    if owners.is_empty() {
        return "the bot has no owner yet, so ask a Tanuki admin for access".to_owned();
    }

    format!("ask one of its owners for access ({})", owners.join(", "))
}

#[derive(Service)]
#[service(dyn Access)]
pub struct AccessService {
    db: Db,
    events: EventSink,
    identities: Dep<dyn Identities>,
}

#[async_trait]
impl Access for AccessService {
    async fn level(&self, bot: &Bot, user_id: Option<Uuid>) -> Result<Option<BotAccessLevel>> {
        match self.find_user(user_id).await? {
            Some(user) => self.level_of(bot, &user).await,
            None => Ok(None),
        }
    }

    async fn allows(&self, bot: &Bot, user_id: Option<Uuid>, level: BotAccessLevel) -> Result<bool> {
        Ok(self.level(bot, user_id).await? >= Some(level))
    }

    async fn require(&self, bot: &Bot, user_id: Option<Uuid>, level: BotAccessLevel) -> Result {
        let unknown = || BotError::NotFound { name: bot.name.clone() };
        let user = self.find_user(user_id).await?.ok_or_else(unknown)?;
        let held = self.level_of(bot, &user).await?.ok_or_else(unknown)?;

        if held >= level {
            return Ok(());
        }

        let owners = self.owner_emails(bot).await?;
        Err(AccessError::Denied { email: user.email, held, bot: bot.name.clone(), needed: level, owners }
            .into())
    }

    async fn owner_emails(&self, bot: &Bot) -> Result<Vec<String>> {
        queries::list_bot_owner_emails(&self.db, bot.id).await
    }

    async fn levels(&self, bots: &[Bot], user_id: Option<Uuid>) -> Result<HashMap<Uuid, BotAccessLevel>> {
        let Some(user) = self.find_user(user_id).await? else {
            return Ok(HashMap::new());
        };

        if self.identities.is_admin(&user) {
            return Ok(bots.iter().map(|bot| (bot.id, BotAccessLevel::Owner)).collect());
        }

        let granted: HashMap<_, _> = queries::list_bot_levels(&self.db, user.id)
            .await?
            .into_iter()
            .map(|found| (found.bot_id, found.level))
            .collect();

        Ok(bots
            .iter()
            .filter_map(|bot| Some((bot.id, granted.get(&bot.id).copied().max(open_level(bot))?)))
            .collect())
    }

    async fn accessible(&self, bots: Vec<Bot>, user_id: Option<Uuid>) -> Result<Vec<Bot>> {
        let levels = self.levels(&bots, user_id).await?;
        Ok(bots.into_iter().filter(|bot| levels.contains_key(&bot.id)).collect())
    }

    async fn list_grants(&self, bot: &Bot) -> Result<Vec<BotGrantListItem>> {
        queries::list_bot_grants(&self.db, bot.id).await
    }

    async fn grant(&self, bot: &Bot, email: &str, level: BotAccessLevel, granted_by: Option<Uuid>) -> Result {
        let user = self.identities.ensure_user(email).await?;

        let Some(held) = queries::find_bot_level(&self.db, bot.id, user.id).await? else {
            queries::create_bot_grant(&self.db, bot.id, user.id, level, granted_by).await?;
            return self.announce(bot, &user, level, None, granted_by).await;
        };

        if held == BotAccessLevel::Owner && level != BotAccessLevel::Owner {
            self.require_other_owner(bot, &user.email).await?;
        }

        queries::update_bot_grant(&self.db, bot.id, user.id, level, granted_by).await?;

        if held != level {
            self.announce(bot, &user, level, Some(held), granted_by).await?;
        }

        Ok(())
    }

    async fn grant_owner(&self, bot: &Bot, user_id: Uuid) -> Result {
        if queries::find_bot_level(&self.db, bot.id, user_id).await?.is_some() {
            return Ok(());
        }

        let user = users::get_user(&self.db, user_id).await?;
        let (level, granted_by) = (BotAccessLevel::Owner, Some(user_id));
        queries::create_bot_grant(&self.db, bot.id, user_id, level, granted_by).await?;
        self.announce(bot, &user, level, None, granted_by).await
    }

    async fn revoke(&self, bot: &Bot, email: &str, revoked_by: Option<Uuid>) -> Result {
        let email = email.trim().to_lowercase();
        let missing = || AccessError::GrantNotFound { bot: bot.name.clone(), email: email.clone() };
        let user = users::find_user_by_email(&self.db, &email).await?.ok_or_else(missing)?;
        let level = queries::find_bot_level(&self.db, bot.id, user.id).await?.ok_or_else(missing)?;

        if level == BotAccessLevel::Owner {
            self.require_other_owner(bot, &email).await?;
        }

        queries::delete_bot_grant(&self.db, bot.id, user.id).await?;
        self.events
            .emit(BotAccessRevoked { bot_id: bot.id, user_id: user.id, email, level, revoked_by })
            .await?;
        Ok(())
    }

    async fn open(&self, bot: &Bot, to_everyone: bool, changed_by: Option<Uuid>) -> Result<Bot> {
        let updated = bots::update_openness(&self.db, bot.id, to_everyone).await?;

        if updated.open_to_everyone != bot.open_to_everyone {
            let changed = BotAccessChanged { bot_id: bot.id, open_to_everyone: to_everyone, changed_by };
            self.events.emit(changed).await?;
        }

        Ok(updated)
    }
}

impl AccessService {
    async fn find_user(&self, user_id: Option<Uuid>) -> Result<Option<User>> {
        match user_id {
            Some(user_id) => users::find_user(&self.db, user_id).await,
            None => Ok(None),
        }
    }

    async fn level_of(&self, bot: &Bot, user: &User) -> Result<Option<BotAccessLevel>> {
        if self.identities.is_admin(user) {
            return Ok(Some(BotAccessLevel::Owner));
        }

        let granted = queries::find_bot_level(&self.db, bot.id, user.id).await?;
        Ok(granted.max(open_level(bot)))
    }

    async fn require_other_owner(&self, bot: &Bot, email: &str) -> Result {
        queries::lock_bot_owners(&self.db, bot.id).await?;

        if self.owner_emails(bot).await?.iter().any(|owner| owner != email) {
            return Ok(());
        }

        Err(AccessError::LastOwner { bot: bot.name.clone(), email: email.to_owned() }.into())
    }

    async fn announce(
        &self,
        bot: &Bot,
        user: &User,
        level: BotAccessLevel,
        previous_level: Option<BotAccessLevel>,
        granted_by: Option<Uuid>,
    ) -> Result {
        let granted = BotAccessGranted {
            bot_id: bot.id,
            user_id: user.id,
            email: user.email.clone(),
            level,
            previous_level,
            granted_by,
        };
        self.events.emit(granted).await?;
        Ok(())
    }
}
