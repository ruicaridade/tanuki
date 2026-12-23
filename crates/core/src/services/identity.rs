use tanuki::models::User;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::services::Identities;

use crate::queries::user as queries;

#[derive(Service)]
#[service(dyn Identities)]
pub struct IdentityService {
    db: Db,
    events: EventSink,
    context: Dep<Context>,
}

#[async_trait]
impl Identities for IdentityService {
    async fn resolve(&self, identity: &VerifiedIdentity) -> Result<User> {
        if let Some(known) = queries::find_user_by_identity(&self.db, identity).await? {
            return self.follow_email(identity, known).await;
        }

        let user = self.ensure_user(&identity.email).await?;

        if !queries::create_identity(&self.db, identity, &user).await? {
            let linked = queries::find_user_by_identity(&self.db, identity).await?;
            return Ok(linked.unwrap_or(user));
        }

        let linked = UserIdentityLinked {
            user_id: user.id,
            plugin: identity.plugin.to_string(),
            external_id: identity.external_id.to_string(),
            email: user.email.clone(),
        };
        let key = format!("{}:{}:{}", UserIdentityLinked::NAME, identity.plugin, identity.external_id);
        self.events.emit(linked.keyed(key)).await?;
        Ok(user)
    }

    async fn ensure_user(&self, email: &str) -> Result<User> {
        let email = email.trim().to_lowercase();

        let Some(created) = queries::create_user(&self.db, &email).await? else {
            return queries::get_user_by_email(&self.db, &email).await;
        };

        let event = UserCreated { user_id: created.id, email: created.email.clone() };
        self.events.emit(event.keyed(format!("{}:{}", UserCreated::NAME, created.id))).await?;
        Ok(created)
    }

    fn is_admin(&self, user: &User) -> bool {
        self.context.settings.admin_emails.iter().any(|email| email.trim().to_lowercase() == user.email)
    }
}

impl IdentityService {
    async fn follow_email(&self, identity: &VerifiedIdentity, user: User) -> Result<User> {
        let email = identity.email.trim().to_lowercase();

        if email == user.email || !queries::update_changed_email(&self.db, identity, &user, &email).await? {
            return Ok(user);
        }

        let changed =
            UserEmailChanged { user_id: user.id, previous_email: user.email.clone(), email: email.clone() };
        self.events.emit(changed).await?;
        Ok(User { email, ..user })
    }
}
