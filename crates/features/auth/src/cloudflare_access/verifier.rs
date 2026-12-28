use std::time::Duration;

use reqwest::Client;
use reqwest::redirect::Policy;
use serde_json::Value;
use tanuki::axum::http::request::Parts;
use tanuki::axum::http::uri::Authority;
use tanuki::http::{HeaderName, Method, RequestError, header};
use tanuki::prelude::*;
use tanuki::tokens::{Algorithm, SigningKeys, TokenError, TokenRules};

use crate::cloudflare_access::errors::AccessError;
use crate::cloudflare_access::schema::{AccessApplication, AccessClaims, AccessToken};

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
        let mut assertions = request.headers.get_all(ASSERTION).iter();
        let Some(assertion) = assertions.next() else {
            return Ok(None);
        };

        let hostname = self.application.hostname.as_str();

        if requested_host(request).as_deref() != Some(hostname) {
            return Err(refusal("unexpected Access host"));
        }

        let only = assertions.next().is_none() && !request.headers.contains_key(header::AUTHORIZATION);
        let assertion = if only { assertion.to_str().ok() } else { None };
        let assertion = assertion.ok_or_else(|| refusal("expected only an Access assertion"))?;
        let sent = |name: &str| request.headers.get(name).map(|value| value.as_bytes());

        let same_origin = match request.method {
            Method::GET | Method::HEAD => {
                sent("sec-fetch-site") != Some(b"cross-site")
                    || sent("sec-fetch-mode") == Some(b"navigate")
                        && sent("sec-fetch-dest") == Some(b"document")
            }
            _ => sent("origin") == Some(format!("https://{hostname}").as_bytes()),
        };

        if !same_origin {
            return Err(refusal("expected a same-origin request"));
        }

        Ok(Some(assertion))
    }

    pub async fn is_answered(&self) -> bool {
        self.keys.are_readable(&self.keys_url).await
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

#[cfg(test)]
mod tests {
    use tanuki::axum::http::Request;

    use super::*;

    const HOST: &str = "tanuki.example.org";

    fn read(method: Method, headers: &[(&str, &str)]) -> Result<Option<String>, String> {
        let application = AccessApplication::new("acme", HOST, &"a".repeat(64)).unwrap();
        let verifier = AccessVerifier::new(application).unwrap();
        let request = headers
            .iter()
            .fold(Request::builder().method(method), |request, (name, value)| request.header(*name, *value));
        let (parts, ()) = request.body(()).unwrap().into_parts();
        let read = verifier.assertion(&parts).map_err(|error| error.to_string());
        read.map(|assertion| assertion.map(str::to_owned))
    }

    #[test]
    fn a_request_without_an_assertion_is_left_to_other_sign_ins() {
        assert_eq!(read(Method::GET, &[("host", HOST)]), Ok(None));
        assert_eq!(read(Method::POST, &[("host", HOST), ("authorization", "Bearer token")]), Ok(None));
    }

    #[test]
    fn an_assertion_counts_only_alone_on_its_own_host() {
        let signed = ("cf-access-jwt-assertion", "signed");
        assert_eq!(read(Method::GET, &[("host", HOST), signed]), Ok(Some("signed".to_owned())));
        assert!(read(Method::GET, &[("host", "other.example.org"), signed]).is_err());
        assert!(read(Method::GET, &[("host", HOST), signed, signed]).is_err());
        assert!(read(Method::GET, &[("host", HOST), signed, ("authorization", "Bearer token")]).is_err());
    }

    #[test]
    fn another_site_can_only_link_here() {
        let from = |method, sent: &[(&str, &str)]| {
            let mut headers = vec![("host", HOST), ("cf-access-jwt-assertion", "signed")];
            headers.extend(sent);
            read(method, &headers).is_ok()
        };
        let cross_site = ("sec-fetch-site", "cross-site");
        let navigates = ("sec-fetch-mode", "navigate");

        assert!(from(Method::GET, &[("sec-fetch-site", "same-origin")]));
        assert!(from(Method::GET, &[cross_site, navigates, ("sec-fetch-dest", "document")]));
        assert!(!from(Method::GET, &[cross_site, navigates, ("sec-fetch-dest", "iframe")]));
        assert!(!from(Method::GET, &[cross_site, ("sec-fetch-mode", "no-cors")]));
        assert!(!from(Method::POST, &[]));
        assert!(!from(Method::POST, &[("origin", "https://other.example.org")]));
        assert!(from(Method::POST, &[("origin", "https://tanuki.example.org")]));
    }
}
