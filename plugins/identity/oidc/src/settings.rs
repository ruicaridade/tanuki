use std::time::Duration;

use garde::Validate;
use serde::de::Error;
use serde::{Deserialize, Deserializer};
use tanuki::text;
use url::{Host, Url};

text!(pub IssuerAddress(1..=500, trim));
text!(pub Audience(1..=200, trim));
text!(pub ClaimName(1..=100, trim));
text!(pub ClientId(1..=200, trim));

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct OidcSettings {
    #[garde(custom(trusted_issuer))]
    pub issuer: IssuerAddress,
    #[serde(default)]
    #[garde(custom(plain_internal_url))]
    pub internal_url: Option<IssuerAddress>,
    pub audience: Audience,
    #[serde(default)]
    pub browser_client_id: Option<ClientId>,
    #[serde(default = "OidcSettings::email_claim")]
    pub email_claim: ClaimName,
    #[serde(default)]
    pub trust_unverified_emails: bool,
    #[serde(default = "OidcSettings::hour", deserialize_with = "seconds")]
    pub discovery_cache_ttl: Duration,
    #[serde(default = "OidcSettings::hour", deserialize_with = "seconds")]
    pub jwks_cache_ttl: Duration,
    #[serde(default = "OidcSettings::pause", deserialize_with = "seconds")]
    pub jwks_refresh_interval: Duration,
    #[serde(default = "OidcSettings::pause", deserialize_with = "seconds")]
    pub provider_retry_interval: Duration,
    #[serde(default = "OidcSettings::email_cache_ttl", deserialize_with = "seconds")]
    pub email_cache_ttl: Duration,
    #[serde(default = "OidcSettings::email_cache_size")]
    #[garde(range(min = 1))]
    pub email_cache_size: u64,
    #[serde(default = "OidcSettings::leeway", deserialize_with = "seconds")]
    pub leeway: Duration,
    #[serde(default = "OidcSettings::request_timeout", deserialize_with = "seconds")]
    pub request_timeout: Duration,
}

impl OidcSettings {
    fn email_claim() -> ClaimName {
        "email".parse().expect("the default claim is a valid name")
    }

    fn hour() -> Duration {
        Duration::from_secs(3600)
    }

    fn pause() -> Duration {
        Duration::from_secs(10)
    }

    fn email_cache_ttl() -> Duration {
        Duration::from_secs(900)
    }

    fn email_cache_size() -> u64 {
        10_000
    }

    fn leeway() -> Duration {
        Duration::from_secs(30)
    }

    fn request_timeout() -> Duration {
        Duration::from_secs(5)
    }
}

pub fn is_private(address: &Url) -> bool {
    address.scheme() == "https"
        || address.scheme() == "http"
            && match address.host() {
                Some(Host::Domain(name)) => name == "localhost",
                Some(Host::Ipv4(address)) => address.is_loopback(),
                Some(Host::Ipv6(address)) => address.is_loopback(),
                None => false,
            }
}

fn trusted_issuer(issuer: &IssuerAddress, (): &()) -> garde::Result {
    let address = Url::parse(issuer.as_str()).map_err(|_| garde::Error::new("the issuer isn't a URL"))?;

    if !is_private(&address) {
        return Err(garde::Error::new("the issuer must use https; only a loopback address may use http"));
    }

    if is_bare(&address) {
        Ok(())
    } else {
        Err(garde::Error::new("the issuer can't carry credentials, a query or a fragment"))
    }
}

fn plain_internal_url(internal: &Option<IssuerAddress>, (): &()) -> garde::Result {
    let Some(internal) = internal else { return Ok(()) };
    let address = Url::parse(internal.as_str());

    if address.is_ok_and(|address| matches!(address.scheme(), "http" | "https") && is_bare(&address)) {
        Ok(())
    } else {
        Err(garde::Error::new(
            "the internal URL is an HTTP address without credentials, a query or a fragment",
        ))
    }
}

fn is_bare(address: &Url) -> bool {
    address.username().is_empty()
        && address.password().is_none()
        && address.query().is_none()
        && address.fragment().is_none()
}

fn seconds<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let seconds = Duration::try_from_secs_f64(f64::deserialize(deserializer)?).map_err(D::Error::custom)?;

    if seconds.is_zero() {
        return Err(D::Error::custom("expected a number of seconds above zero"));
    }

    Ok(seconds)
}
