use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use secrecy::{ExposeSecret, SecretString};
use subtle::ConstantTimeEq;
use tanuki::http::header::{AUTHORIZATION, ORIGIN};
use tanuki::prelude::*;

use crate::errors::WorkerError;

pub struct Credential(SecretString);

impl Credential {
    #[cfg(test)]
    pub const fn new(token: SecretString) -> Self {
        Self(token)
    }

    pub fn matches(&self, token: &SecretString) -> bool {
        self.0.expose_secret().as_bytes().ct_eq(token.expose_secret().as_bytes()).into()
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Credential {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self> {
        let sent = parts.headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok());

        match sent.and_then(|value| value.strip_prefix("Bearer ")) {
            Some(token) if !parts.headers.contains_key(ORIGIN) => Ok(Self(token.into())),
            _ => Err(WorkerError::Credential.into()),
        }
    }
}

pub fn issue_token() -> SecretString {
    BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>()).into()
}
