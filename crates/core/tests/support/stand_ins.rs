use std::collections::{HashMap, HashSet};

use tanuki::models::Subscription;
use tanuki::prelude::*;
use tanuki::queries::bot::{find_bot, find_bot_by_id};
use tanuki::queries::user::find_user_by_email;
use tanuki::schema::access::BotGrantListItem;
use tanuki::schema::bot::{BotCreate, BotPatch, BotProfilePatch};
use tanuki::schema::connection::{BotConnectionVersion, UnsealedConnection};
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::services::{Access, Author, Bots, ConnectionResolver, Identities, Subscriptions};

const NEEDED: &str = "these tests don't need it";

#[derive(Service)]
#[service(dyn Bots)]
struct StandInBots {
    db: Db,
}

#[async_trait]
impl Bots for StandInBots {
    async fn sync_builtins(&self) -> Result {
        unimplemented!("{NEEDED}")
    }

    async fn list(&self) -> Result<Vec<Bot>> {
        unimplemented!("{NEEDED}")
    }

    async fn get(&self, name: &str) -> Result<Bot> {
        Ok(find_bot(&self.db, name).await?.expect("the test created this bot"))
    }

    async fn find(&self, bot_id: Uuid) -> Result<Option<Bot>> {
        find_bot_by_id(&self.db, bot_id).await
    }

    async fn create(&self, _: BotCreate) -> Result<Bot> {
        unimplemented!("{NEEDED}")
    }

    async fn update(&self, _: &Bot, _: BotPatch) -> Result<Bot> {
        unimplemented!("{NEEDED}")
    }

    async fn update_profile(&self, _: &Bot, _: BotProfilePatch) -> Result<Bot> {
        unimplemented!("{NEEDED}")
    }

    async fn delete(&self, _: &Bot) -> Result {
        unimplemented!("{NEEDED}")
    }
}

#[derive(Service)]
#[service(dyn Access)]
struct StandInAccess {}

#[async_trait]
impl Access for StandInAccess {
    async fn level(&self, _: &Bot, user_id: Option<Uuid>) -> Result<Option<BotAccessLevel>> {
        Ok(user_id.map(|_| BotAccessLevel::Owner))
    }

    async fn allows(&self, _: &Bot, user_id: Option<Uuid>, _: BotAccessLevel) -> Result<bool> {
        Ok(user_id.is_some())
    }

    async fn require(&self, _: &Bot, _: Option<Uuid>, _: BotAccessLevel) -> Result {
        Ok(())
    }

    async fn owner_emails(&self, _: &Bot) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    async fn levels(&self, _: &[Bot], _: Option<Uuid>) -> Result<HashMap<Uuid, BotAccessLevel>> {
        unimplemented!("{NEEDED}")
    }

    async fn accessible(&self, _: Vec<Bot>, _: Option<Uuid>) -> Result<Vec<Bot>> {
        unimplemented!("{NEEDED}")
    }

    async fn list_grants(&self, _: &Bot) -> Result<Vec<BotGrantListItem>> {
        unimplemented!("{NEEDED}")
    }

    async fn grant(&self, _: &Bot, _: &str, _: BotAccessLevel, _: Option<Uuid>) -> Result {
        unimplemented!("{NEEDED}")
    }

    async fn grant_owner(&self, _: &Bot, _: Uuid) -> Result {
        unimplemented!("{NEEDED}")
    }

    async fn revoke(&self, _: &Bot, _: &str, _: Option<Uuid>) -> Result {
        unimplemented!("{NEEDED}")
    }
}

#[derive(Service)]
#[service(dyn Subscriptions)]
struct StandInSubscriptions {}

#[async_trait]
impl Subscriptions for StandInSubscriptions {
    async fn create_managed(&self, _: &Bot, _: SubscriptionCreate, _: &Author) -> Result<Subscription> {
        unimplemented!("{NEEDED}")
    }

    async fn subscribe(&self, _: &Bot, _: SubscriptionCreate, _: &Author) -> Result<Subscription> {
        unimplemented!("{NEEDED}")
    }

    async fn ensure(&self, _: &Bot, _: SubscriptionCreate, _: &Author) -> Result {
        unimplemented!("{NEEDED}")
    }

    async fn list(&self, _: &Bot) -> Result<Vec<Subscription>> {
        unimplemented!("{NEEDED}")
    }

    async fn unsubscribe(&self, _: &Bot, _: Uuid, _: &str, _: Option<Uuid>) -> Result {
        unimplemented!("{NEEDED}")
    }

    async fn connected_plugins(&self, _: &Bot) -> Result<HashSet<String>> {
        Ok(HashSet::new())
    }
}

#[derive(Service)]
#[service(dyn ConnectionResolver)]
struct StandInConnections {}

#[async_trait]
impl ConnectionResolver for StandInConnections {
    async fn resolve_assignment(&self, _: &str, _: &BotConnectionVersion) -> Result<UnsealedConnection> {
        unimplemented!("{NEEDED}")
    }

    async fn unsealed(&self, _: &Bot) -> Result<HashMap<String, UnsealedConnection>> {
        Ok(HashMap::new())
    }
}

#[derive(Service)]
#[service(dyn Identities)]
struct StandInIdentities {
    db: Db,
    context: Dep<Context>,
}

#[async_trait]
impl Identities for StandInIdentities {
    async fn resolve(&self, identity: &VerifiedIdentity) -> Result<User> {
        self.ensure_user(&identity.email).await
    }

    async fn ensure_user(&self, email: &str) -> Result<User> {
        Ok(find_user_by_email(&self.db, email).await?.expect("the test created this user"))
    }

    fn is_admin(&self, user: &User) -> bool {
        self.context.settings.admin_emails.contains(&user.email)
    }
}
