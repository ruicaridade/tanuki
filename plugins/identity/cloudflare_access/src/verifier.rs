use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;
use serde_json::Value;
use tanuki::axum::http::request::Parts;
use tanuki::axum::http::uri::Authority;
use tanuki::http::{HeaderName, Method, RequestError, header};
use tanuki::prelude::*;
use tanuki::tokens::{Algorithm, SigningKeys, TokenError, TokenRules};

use crate::errors::AccessError;
use crate::schema::{AccessApplication, AccessClaims, AccessToken};

const ASSERTION: HeaderName = HeaderName::from_static("cf-access-jwt-assertion");
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const KEY_LIFETIME: Duration = Duration::from_secs(3600);
const REFRESH_INTERVAL: Duration = Duration::from_secs(10);

pub struct AccessVerifier {
    application: AccessApplication,
    issuer: String,
    keys_url: String,
    keys: SigningKeys,
}

impl AccessVerifier {
    pub fn new(application: AccessApplication) -> Result<Self> {
        let client = Client::builder().timeout(REQUEST_TIMEOUT).redirect(Policy::none()).build()?;
        let issuer = application.issuer();

        Ok(Self {
            keys_url: format!("{issuer}/cdn-cgi/access/certs"),
            keys: SigningKeys::new(client, KEY_LIFETIME, REFRESH_INTERVAL, REFRESH_INTERVAL),
            application,
            issuer,
        })
    }

    pub fn assertion<'a>(&self, request: &'a Parts) -> Result<Option<&'a str>> {
        let hostname = self.application.hostname.as_str();
        let mut assertions = request.headers.get_all(ASSERTION).iter();
        let assertion = assertions.next();

        if requested_host(request).as_deref() != Some(hostname) {
            return match assertion {
                Some(_) => Err(refusal("unexpected Access host")),
                None => Ok(None),
            };
        }

        let only = assertions.next().is_none() && !request.headers.contains_key(header::AUTHORIZATION);
        let assertion = assertion.filter(|_| only).and_then(|value| value.to_str().ok());
        let assertion = assertion.ok_or_else(|| refusal("expected only an Access assertion"))?;
        let reads = matches!(request.method, Method::GET | Method::HEAD);
        let origin = request.headers.get(header::ORIGIN).map(|origin| origin.as_bytes());

        if !reads && origin != Some(format!("https://{hostname}").as_bytes()) {
            return Err(refusal("expected a same-origin request"));
        }

        Ok(Some(assertion))
    }

    pub async fn verify(&self, assertion: &str) -> Result<AccessClaims> {
        let rules = TokenRules {
            issuers: &[&self.issuer],
            audience: self.application.audience.as_str(),
            algorithms: &[Algorithm::RS256],
            required: &["iss", "aud", "exp", "iat", "sub"],
            leeway: Duration::ZERO,
        };
        let claims = self.keys.verify(&self.keys_url, assertion, &rules).await.map_err(refuse)?;
        let AccessToken::App(claims) =
            serde_json::from_value(Value::Object(claims)).map_err(|_| refusal("invalid Access assertion"))?;
        Ok(claims)
    }
}

fn requested_host(request: &Parts) -> Option<String> {
    let host = request.headers.get(header::HOST).and_then(|host| host.to_str().ok());
    let authority = match host {
        Some(host) => host.parse::<Authority>().ok()?,
        None => request.uri.authority()?.clone(),
    };
    Some(authority.host().to_lowercase())
}

fn refusal(reason: &str) -> Error {
    RequestError::InvalidCredentials { reason: reason.to_owned() }.into()
}

fn refuse(error: TokenError) -> Error {
    match error {
        TokenError::ProviderUnavailable(_) => AccessError::SigningKeysUnavailable.into(),
        TokenError::UnknownKey(_) => refusal("unknown Access signing key"),
        _ => refusal("invalid Access assertion"),
    }
}
