use std::str::FromStr;
use std::time::Duration;

use moka::future::Cache;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode, Url};
use tanuki::http::RequestError;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::tokens::{Algorithm, Refreshed, SigningKeys, TokenError, TokenRules, read_capped, read_document};
use tracing::warn;

use crate::oidc::errors::OidcError;
use crate::oidc::schema::{BrowserSignIn, Claims, Discovery};
use crate::oidc::settings::{OidcSettings, is_private};

const FRESH: Duration = Duration::from_secs(10);
const DISCOVERY_PATH: &str = "/.well-known/openid-configuration";
const REQUIRED_CLAIMS: &[&str] = &["exp", "iss", "aud", "sub"];
const ALGORITHMS: &[Algorithm] = &[
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];

pub struct OidcVerifier {
    client: Client,
    settings: OidcSettings,
    discovery: Refreshed<Arc<Discovery>, String>,
    keys: SigningKeys,
    emails: Cache<String, String>,
}

impl OidcVerifier {
    pub fn new(settings: OidcSettings) -> Result<Self> {
        let client = Client::builder().timeout(settings.request_timeout).redirect(Policy::none()).build()?;

        Ok(Self {
            discovery: Refreshed::new(settings.provider_retry_interval),
            keys: SigningKeys::new(
                client.clone(),
                settings.jwks_cache_ttl,
                settings.jwks_refresh_interval,
                settings.provider_retry_interval,
            ),
            emails: Cache::builder()
                .max_capacity(settings.email_cache_size)
                .time_to_live(settings.email_cache_ttl)
                .build(),
            client,
            settings,
        })
    }

    pub fn browser_sign_in(&self) -> Option<BrowserSignIn> {
        let client_id = self.settings.browser_client_id.as_ref()?;

        Some(BrowserSignIn {
            issuer: self.settings.issuer.to_string(),
            client_id: client_id.to_string(),
            audience: self.settings.audience.to_string(),
        })
    }

    pub async fn browser_addresses(&self) -> Vec<Url> {
        if self.settings.browser_client_id.is_none() {
            return Vec::new();
        }

        let discovered = self.discovery().await.ok();
        let token_endpoint = discovered.as_ref().and_then(|found| found.token_endpoint.as_deref());
        let addresses = [Some(self.settings.issuer.as_str()), token_endpoint];
        addresses.into_iter().flatten().filter_map(|address| Url::parse(address).ok()).collect()
    }

    pub async fn is_answered(&self) -> bool {
        let Ok(discovery) = self.discovery.get(FRESH, self.discover()).await else {
            return false;
        };

        self.keys.are_readable(&discovery.jwks_uri).await
    }

    pub async fn identify(&self, token: &str) -> Result<VerifiedIdentity> {
        let discovery = self.discovery().await?;
        let rules = TokenRules {
            issuers: &[&discovery.issuer],
            audience: self.settings.audience.as_str(),
            algorithms: ALGORITHMS,
            required: REQUIRED_CLAIMS,
            leeway: self.settings.leeway,
        };
        let claims = self.keys.verify(&discovery.jwks_uri, token, &rules).await.map_err(refuse)?;
        let claims = Claims::new(claims);
        let subject = claims.text("sub").unwrap_or_default();
        let external_id = usable(subject, "the token carries no usable subject")?;
        let email = self.email(token, &claims, subject, &discovery).await?;

        Ok(VerifiedIdentity {
            plugin: usable("oidc", "the plugin has no usable name")?,
            external_id,
            email: usable(&email, "the token carries no usable email address")?,
        })
    }

    async fn email(
        &self,
        token: &str,
        claims: &Claims,
        subject: &str,
        discovery: &Discovery,
    ) -> Result<String> {
        let claim = self.settings.email_claim.as_str();

        let carried = claims.text(claim);

        if let Some(email) = carried
            && self.confirmed(claims)?
        {
            return Ok(email.to_owned());
        }

        if let Some(email) = self.emails.get(subject).await {
            return Ok(email);
        }

        let missing = |reason: String| match carried {
            Some(_) => unconfirmed(),
            None => refusal(reason),
        };
        let Some(endpoint) = &discovery.userinfo_endpoint else {
            return Err(missing(format!("the token carries no '{claim}' claim")));
        };
        let Some(info) = self.user_info(endpoint, token).await? else {
            return Err(missing("the identity provider rejected the token".to_owned()));
        };

        if info.text("sub") != Some(subject) {
            return Err(refusal("the userinfo response is about another subject"));
        }

        let found = info.text(claim);
        let found = found
            .ok_or_else(|| missing(format!("the identity provider knows no '{claim}' for this token")))?;

        if !self.confirmed(&info)? {
            return Err(unconfirmed());
        }

        self.emails.insert(subject.to_owned(), found.to_owned()).await;
        Ok(found.to_owned())
    }

    fn confirmed(&self, claims: &Claims) -> Result<bool> {
        match claims.email_verified() {
            Some(true) => Ok(true),
            Some(false) => Err(refusal("the email address on this token isn't verified")),
            None => Ok(self.settings.trust_unverified_emails),
        }
    }

    async fn user_info(&self, endpoint: &str, token: &str) -> Result<Option<Claims>> {
        let sent = self.client.get(endpoint).bearer_auth(token).send().await;
        let response = sent.map_err(|_| unavailable(&format!("{endpoint} couldn't be read")))?;

        match response.status() {
            StatusCode::OK => {
                let read = read_capped(response).await;
                let claims = read.and_then(|body| serde_json::from_slice(&body).ok());
                claims.map(Some).ok_or_else(|| unavailable("the userinfo response couldn't be read"))
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Ok(None),
            status => Err(unavailable(&format!("{endpoint} answered {}", status.as_u16()))),
        }
    }

    async fn discovery(&self) -> Result<Arc<Discovery>> {
        let found = self.discovery.get(self.settings.discovery_cache_ttl, self.discover()).await;
        found.map_err(|reason| unavailable(&reason))
    }

    async fn discover(&self) -> Result<Arc<Discovery>, String> {
        let issuer = self.settings.issuer.as_str().trim_end_matches('/');
        let document = read_document(&self.client, &self.reach(&format!("{issuer}{DISCOVERY_PATH}"))).await?;
        let mut found: Discovery = serde_json::from_slice(&document)
            .map_err(|_| "the discovery document couldn't be read".to_owned())?;

        if found.issuer.trim_end_matches('/') != issuer {
            return Err(format!("the discovery document names issuer '{}'", found.issuer.escape_debug()));
        }

        let addresses = [Some(&found.jwks_uri), found.userinfo_endpoint.as_ref()];
        let private = |address: &String| Url::parse(address).is_ok_and(|address| is_private(&address));

        if !addresses.into_iter().flatten().all(private) {
            return Err("the discovery document names an address that isn't https".to_owned());
        }

        found.jwks_uri = self.reach(&found.jwks_uri);
        found.userinfo_endpoint = found.userinfo_endpoint.map(|endpoint| self.reach(&endpoint));
        Ok(Arc::new(found))
    }

    fn reach(&self, address: &str) -> String {
        let issuer = self.settings.issuer.as_str().trim_end_matches('/');
        let internal = self.settings.internal_url.as_ref().map(|url| url.as_str().trim_end_matches('/'));

        match (internal, address.strip_prefix(issuer)) {
            (Some(internal), Some(path)) if path.starts_with('/') => format!("{internal}{path}"),
            _ => address.to_owned(),
        }
    }
}

fn usable<T: FromStr>(text: &str, reason: &str) -> Result<T> {
    text.parse().map_err(|_| refusal(reason))
}

fn refusal(reason: impl Into<String>) -> Error {
    RequestError::InvalidCredentials { reason: reason.into() }.into()
}

fn unconfirmed() -> Error {
    refusal(
        "the identity provider doesn't say whether this email address is verified; an operator who trusts \
        it can set TANUKI_OIDC_TRUST_UNVERIFIED_EMAILS",
    )
}

fn unavailable(reason: &str) -> Error {
    warn!(reason, "the identity provider couldn't be reached");
    OidcError::ProviderUnavailable.into()
}

fn refuse(error: TokenError) -> Error {
    match error {
        TokenError::ProviderUnavailable(reason) => unavailable(&reason),
        refused => refusal(refused.to_string()),
    }
}
