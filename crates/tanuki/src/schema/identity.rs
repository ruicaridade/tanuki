use uuid::Uuid;

use crate::schema::schema;
use crate::text;

text!(pub IdentityPlugin(1..=50));
text!(pub IdentitySubject(1..=200, trim));
text!(pub UserEmail(3..=320, trim, lowercase));

#[schema]
pub struct VerifiedIdentity {
    pub plugin: IdentityPlugin,
    pub external_id: IdentitySubject,
    pub email: UserEmail,
}

#[schema]
pub struct UserDetail {
    pub id: Uuid,
    pub email: String,
    pub admin: bool,
}
