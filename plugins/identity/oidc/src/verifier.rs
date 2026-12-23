use std::str::FromStr;

use moka::future::Cache;
use reqwest::{Client, StatusCode, Url};
use tanuki::http::RequestError;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::tokens::{Algorithm, Refreshed, SigningKeys, TokenError, TokenRules, read_document};

use crate::errors::OidcError;
use crate::schema::{BrowserSignIn, Claims, Discovery};
use crate::settings::OidcSettings;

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
        let client = Client::builder().timeout(settings.request_timeout).build()?;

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

        if let Some(email) = claims.text(claim) {
            return verified(claims, email);
        }

        if let Some(email) = self.emails.get(subject).await {
            return Ok(email);
        }

        let Some(endpoint) = &discovery.userinfo_endpoint else {
            return Err(refusal(format!("the token carries no '{claim}' claim")));
        };
        let info = self.user_info(endpoint, token).await?;

        if info.text("sub") != Some(subject) {
            return Err(refusal("the userinfo response is about another subject"));
        }

        let found = info.text(claim);
        let found = found
            .ok_or_else(|| refusal(format!("the identity provider knows no '{claim}' for this token")))?;
        let email = verified(&info, found)?;
        self.emails.insert(subject.to_owned(), email.clone()).await;
        Ok(email)
    }

    async fn user_info(&self, endpoint: &str, token: &str) -> Result<Claims> {
        let sent = self.client.get(endpoint).bearer_auth(token).send().await;
        let response = sent.map_err(|_| unavailable(format!("{endpoint} couldn't be read")))?;

        match response.status() {
            StatusCode::OK => {
                let read = response.json().await;
                read.map_err(|_| unavailable("the userinfo response couldn't be read".to_owned()))
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err(refusal("the identity provider rejected the token"))
            }
            status => Err(unavailable(format!("{endpoint} answered {}", status.as_u16()))),
        }
    }

    async fn discovery(&self) -> Result<Arc<Discovery>> {
        let found = self.discovery.get(self.settings.discovery_cache_ttl, self.discover()).await;
        found.map_err(unavailable)
    }

    async fn discover(&self) -> Result<Arc<Discovery>, String> {
        let issuer = self.settings.issuer.as_str().trim_end_matches('/');
        let document = read_document(&self.client, &format!("{issuer}{DISCOVERY_PATH}")).await?;
        let found: Discovery = serde_json::from_slice(&document)
            .map_err(|_| "the discovery document couldn't be read".to_owned())?;

        if found.issuer.trim_end_matches('/') != issuer {
            return Err(format!("the discovery document names issuer '{}'", found.issuer.escape_debug()));
        }

        Ok(Arc::new(found))
    }
}

fn verified(claims: &Claims, email: &str) -> Result<String> {
    if claims.denies_email() {
        return Err(refusal("the email address on this token isn't verified"));
    }

    Ok(email.to_owned())
}

fn usable<T: FromStr>(text: &str, reason: &str) -> Result<T> {
    text.parse().map_err(|_| refusal(reason))
}

fn refusal(reason: impl Into<String>) -> Error {
    RequestError::InvalidCredentials { reason: reason.into() }.into()
}

fn unavailable(reason: String) -> Error {
    OidcError::ProviderUnavailable { reason }.into()
}

fn refuse(error: TokenError) -> Error {
    match error {
        TokenError::ProviderUnavailable(reason) => unavailable(reason),
        refused => refusal(refused.to_string()),
    }
}
