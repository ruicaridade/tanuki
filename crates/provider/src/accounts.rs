use async_trait::async_trait;
use tanuki_protocol::{AccountKind, SignInStep};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum SignInError {
    #[error("{0}")]
    Refused(String),
    #[error("the sign-in page closed")]
    Closed,
}

#[async_trait]
pub trait SignInPage: Send + Sync {
    async fn show(&self, step: SignInStep) -> Result<(), SignInError>;

    async fn code(&self) -> Result<String, SignInError>;
}

#[async_trait]
pub trait Accounts: Send + Sync {
    fn kind(&self) -> AccountKind;

    async fn sign_in(&self, bot: Uuid, method: &str, page: &dyn SignInPage) -> Result<(), SignInError>;

    async fn sign_out(&self, bot: Uuid) -> Result<(), SignInError>;
}
