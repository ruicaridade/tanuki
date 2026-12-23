use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use ip_network::{IpNetwork, Ipv6Network};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::lookup_host;
use url::{Host, Url};

pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = lookup_host((name.as_str(), 0)).await?.collect();

            if addresses.is_empty() || !addresses.iter().all(|address| is_public(address.ip())) {
                let refusal = "the address isn't public";
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, refusal).into());
            }

            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

pub fn is_allowed(url: &Url) -> bool {
    let public = match url.host() {
        Some(Host::Domain(_)) => true,
        Some(Host::Ipv4(address)) => is_public(address.into()),
        Some(Host::Ipv6(address)) => is_public(address.into()),
        None => false,
    };

    public && matches!(url.scheme(), "http" | "https")
}

fn is_public(address: IpAddr) -> bool {
    let address = address.to_canonical();
    let translated = match address {
        IpAddr::V6(address) => translations().iter().any(|network| network.contains(address)),
        IpAddr::V4(_) => false,
    };

    IpNetwork::from(address).is_global() && !translated
}

fn translations() -> [Ipv6Network; 2] {
    [
        Ipv6Network::new_truncate(Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0), 96),
        Ipv6Network::new_truncate(Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    ]
    .map(|network| network.unwrap_or(Ipv6Network::from(Ipv6Addr::UNSPECIFIED)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses_are_allowed() {
        for url in [
            "http://127.0.0.1/",
            "http://10.0.0.8/",
            "http://169.254.169.254/latest/meta-data",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[64:ff9b::a9fe:a9fe]/",
            "http://[2002:7f00:1::]/",
            "file:///etc/passwd",
        ] {
            assert!(!is_allowed(&Url::parse(url).unwrap()), "{url}");
        }
        assert!(is_allowed(&Url::parse("https://93.184.216.34/").unwrap()));
        assert!(is_allowed(&Url::parse("https://example.com/").unwrap()));
    }
}
