use uuid::Uuid;

use crate::event::event;

#[event("user.created")]
pub struct UserCreated {
    pub user_id: Uuid,
    pub email: String,
}

#[event("user.email.changed")]
pub struct UserEmailChanged {
    pub user_id: Uuid,
    pub previous_email: String,
    pub email: String,
}

#[event("user.identity.linked", trigger_fields(plugin))]
pub struct UserIdentityLinked {
    pub user_id: Uuid,
    pub plugin: String,
    pub external_id: String,
    pub email: String,
}
