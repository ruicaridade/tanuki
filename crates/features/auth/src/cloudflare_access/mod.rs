mod errors;
mod schema;
mod verifier;

use tanuki::axum::http::request::Parts;
use tanuki::hooks::Owner;
use tanuki::http::LogoutPath;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::settings::from_env;

use crate::cloudflare_access::verifier::AccessVerifier;

pub use crate::cloudflare_access::schema::AccessApplication;

const NAME: &str = "cloudflare_access";
const LOGOUT: &str = "/cdn-cgi/access/logout";

#[plugin("cloudflare_access", built_in, roles(IdentitySource, HealthSource))]
pub struct CloudflareAccess {
    application: AccessApplication,
}

impl CloudflareAccess {
    pub fn new(application: AccessApplication) -> Self {
        Self { application }
    }
}

impl Load for CloudflareAccess {
    fn load() -> Result<Self> {
        Ok(Self::new(from_env("TANUKI_CLOUDFLARE_ACCESS_")?))
    }
}

#[async_trait]
impl Plugin for CloudflareAccess {
    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(Arc::new(AccessVerifier::new(self.application.clone())?));
        Ok(())
    }
}

#[async_trait]
impl IdentitySource for CloudflareAccess {
    async fn identify(&self, scope: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let verifier = scope.get::<AccessVerifier>().await?;

        let Some(assertion) = verifier.assertion(request)? else {
            return Ok(None);
        };
        let claims = verifier.verify(assertion).await?;
        let _ = scope.clone().supply(Arc::new(LogoutPath(LOGOUT)));

        Ok(Some(VerifiedIdentity {
            plugin: NAME.parse().expect("the plugin's name is a valid identity plugin"),
            external_id: claims.sub,
            email: claims.email,
        }))
    }
}

#[async_trait]
impl HealthSource for CloudflareAccess {
    fn part(&self) -> Part {
        Part::named(PartKind::SignIn, self.name())
    }

    async fn health(&self, scope: &Scope) -> Result<PartHealth> {
        if scope.get::<AccessVerifier>().await?.is_answered().await {
            return Ok(PartHealth::working());
        }

        Ok(PartHealth::not_working(
            "The signing keys can't be read.",
            "Check the team's name and that Tanuki can reach it.",
        ))
    }
}
