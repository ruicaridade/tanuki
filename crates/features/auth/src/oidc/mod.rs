mod errors;
mod routes;
mod schema;
mod settings;
#[cfg(test)]
mod tests;
mod verifier;

use reqwest::Url;
use tanuki::axum::http::request::Parts;
use tanuki::hooks::Owner;
use tanuki::http::{Router, header};
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::settings::from_env;

use crate::oidc::verifier::OidcVerifier;

#[plugin("oidc", built_in, roles(IdentitySource, HealthSource))]
#[derive(Default)]
pub struct Oidc;

#[async_trait]
impl Plugin for Oidc {
    fn routes(&self) -> Router {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(OidcVerifier::new(from_env("TANUKI_OIDC_")?)?));
        Ok(())
    }
}

#[async_trait]
impl IdentitySource for Oidc {
    fn browser_sign_in(&self) -> Option<&'static str> {
        Some(routes::BROWSER)
    }

    async fn browser_addresses(&self, scope: &Scope) -> Result<Vec<Url>> {
        Ok(scope.get::<OidcVerifier>().await?.browser_addresses().await)
    }

    async fn identify(&self, scope: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let authorization = request.headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());

        match authorization.and_then(bearer_token) {
            Some(token) => Ok(Some(scope.get::<OidcVerifier>().await?.identify(token).await?)),
            None => Ok(None),
        }
    }
}

#[async_trait]
impl HealthSource for Oidc {
    fn part(&self) -> Part {
        Part::named(PartKind::SignIn, self.name())
    }

    async fn health(&self, scope: &Scope) -> Result<PartHealth> {
        if scope.get::<OidcVerifier>().await?.is_answered().await {
            return Ok(PartHealth::working());
        }

        Ok(PartHealth::not_working(
            "The provider gives no usable answer.",
            "Check that it's running and that its issuer matches.",
        ))
    }
}

fn bearer_token(authorization: &str) -> Option<&str> {
    let (scheme, token) = authorization.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
