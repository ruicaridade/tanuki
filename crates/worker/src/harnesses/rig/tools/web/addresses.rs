use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::LazyLock;

use ip_network::{IpNetwork, Ipv6Network};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::net::lookup_host;
use url::{Host, Url};

static GLOBAL_UNICAST: LazyLock<Ipv6Network> = LazyLock::new(|| "2000::/3".parse().expect("a valid network"));

static REFUSED: LazyLock<[IpNetwork; 6]> = LazyLock::new(|| {
    ["168.63.129.16/32", "224.0.0.0/4", "2001::/23", "2001:db8::/32", "2002::/16", "3fff::/20"]
        .map(|network| network.parse().expect("a valid network"))
});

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
    let reachable = match address {
        IpAddr::V4(_) => true,
        IpAddr::V6(address) => GLOBAL_UNICAST.contains(address) && !is_isatap(address),
    };

    reachable
        && IpNetwork::from(address).is_global()
        && !REFUSED.iter().any(|network| network.contains(address))
}

fn is_isatap(address: Ipv6Addr) -> bool {
    let [_, _, _, _, scope, marker, _, _] = address.segments();
    matches!(scope, 0 | 0x200) && marker == 0x5efe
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
            "http://168.63.129.16/",
            "http://192.0.0.192/",
            "http://224.0.0.1/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[64:ff9b::a9fe:a9fe]/",
            "http://[64:ff9b:1::a9fe:a9fe]/",
            "http://[2002:7f00:1::]/",
            "http://[2001:0:7f00:1::]/",
            "http://[2001:db8::1]/",
            "http://[2600:1f00::5efe:a00:1]/",
            "http://[2600:1f00::200:5efe:a00:1]/",
            "http://[::7f00:1]/",
            "http://[fd00:ec2::254]/",
            "file:///etc/passwd",
        ] {
            assert!(!is_allowed(&Url::parse(url).unwrap()), "{url}");
        }
        for url in ["https://93.184.216.34/", "https://[2606:4700:4700::1111]/", "https://example.com/"] {
            assert!(is_allowed(&Url::parse(url).unwrap()), "{url}");
        }
    }
}
