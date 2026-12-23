use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use tanuki::Error;
use tanuki::http::{HeaderName, HeaderValue, StatusCode, header};
use tanuki::quota::{Quota, TooManyRequests};
use tanuki::settings::Settings;

use crate::routers::PROBES;

const MINUTE: Duration = Duration::from_secs(60);
const TEN_MINUTES: Duration = Duration::from_secs(600);

const REFUSALS: [StatusCode; 4] =
    [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN, StatusCode::NOT_FOUND, StatusCode::TOO_MANY_REQUESTS];

const PROTECTIONS: [(HeaderName, &str); 8] = [
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::REFERRER_POLICY, "no-referrer"),
    (header::X_FRAME_OPTIONS, "DENY"),
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
    (
        HeaderName::from_static("permissions-policy"),
        "accelerometer=(), autoplay=(), bluetooth=(), browsing-topics=(), camera=(), clipboard-read=(), \
        display-capture=(), encrypted-media=(), fullscreen=(), gamepad=(), geolocation=(), gyroscope=(), \
        hid=(), idle-detection=(), local-fonts=(), magnetometer=(), microphone=(), midi=(), payment=(), \
        picture-in-picture=(), publickey-credentials-create=(), publickey-credentials-get=(), \
        screen-wake-lock=(), serial=(), storage-access=(), usb=(), web-share=(), window-management=(), \
        xr-spatial-tracking=()",
    ),
    (header::STRICT_TRANSPORT_SECURITY, "max-age=31536000"),
    (HeaderName::from_static("cross-origin-opener-policy"), "same-origin"),
    (header::CACHE_CONTROL, "private, no-store"),
];

pub async fn protect(mut response: Response) -> Response {
    for (name, value) in PROTECTIONS {
        response.headers_mut().entry(name).or_insert(HeaderValue::from_static(value));
    }

    response
}

pub fn limit_addresses(router: Router, settings: &Settings) -> Router {
    let Some(header) = settings.client_address_header.clone() else {
        return router;
    };

    let limits = AddressLimits {
        header,
        requests: Quota::new("requests per address and minute", settings.address_requests_per_minute, MINUTE),
        refusals: Quota::new("refusals per address in ten minutes", settings.address_refusals, TEN_MINUTES),
    };
    router.layer(from_fn_with_state(Arc::new(limits), limit_address))
}

struct AddressLimits {
    header: HeaderName,
    requests: Quota<IpAddr>,
    refusals: Quota<IpAddr>,
}

impl AddressLimits {
    fn address(&self, request: &Request) -> Option<IpAddr> {
        if PROBES.contains(&request.uri().path()) {
            return None;
        }

        let written = request.headers().get_all(&self.header).iter().next_back()?;
        parse_address(written.to_str().ok()?)
    }

    async fn admit(&self, address: &IpAddr) -> Result<(), TooManyRequests> {
        self.refusals.check(address).await?;
        self.requests.spend(address).await
    }
}

async fn limit_address(State(limits): State<Arc<AddressLimits>>, request: Request, next: Next) -> Response {
    let Some(address) = limits.address(&request) else {
        return next.run(request).await;
    };

    let response = match limits.admit(&address).await {
        Ok(()) => next.run(request).await,
        Err(refused) => Error::from(refused).into_response(),
    };

    if REFUSALS.contains(&response.status()) {
        let _ = limits.refusals.spend(&address).await;
    }

    response
}

fn parse_address(written: &str) -> Option<IpAddr> {
    let nearest = written.rsplit(',').next()?.trim();
    let address = nearest.parse().or_else(|_| nearest.parse().map(|socket: SocketAddr| socket.ip())).ok()?;

    Some(match IpAddr::to_canonical(&address) {
        IpAddr::V6(address) => {
            let [first, second, third, fourth, ..] = address.segments();
            Ipv6Addr::new(first, second, third, fourth, 0, 0, 0, 0).into()
        }
        address => address,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_the_one_the_nearest_proxy_wrote() {
        let parsed = |written: &str| parse_address(written).map(|address| address.to_string());

        assert_eq!(parsed("203.0.113.9").as_deref(), Some("203.0.113.9"));
        assert_eq!(parsed("198.51.100.1, 203.0.113.9:4711").as_deref(), Some("203.0.113.9"));
        assert_eq!(parsed("::ffff:203.0.113.9").as_deref(), Some("203.0.113.9"));
        assert_eq!(parsed("2001:db8:1:2:3:4:5:6").as_deref(), Some("2001:db8:1:2::"));
        assert_eq!(parsed("[2001:db8:1:2::7]:443").as_deref(), Some("2001:db8:1:2::"));
        assert_eq!(parsed("203.0.113.9, unknown"), None);
        assert_eq!(parsed(""), None);
    }
}
