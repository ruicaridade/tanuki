use std::net::{IpAddr, Ipv6Addr};
use std::sync::LazyLock;

use ip_network::{IpNetwork, Ipv6Network};
use url::{Host, Url};

const PRIVATE_NAMES: [&str; 3] = ["localhost", "local", "internal"];

static GLOBAL_UNICAST: LazyLock<Ipv6Network> = LazyLock::new(|| "2000::/3".parse().expect("a valid network"));

static REFUSED: LazyLock<[IpNetwork; 6]> = LazyLock::new(|| {
    ["168.63.129.16/32", "224.0.0.0/4", "2001::/23", "2001:db8::/32", "2002::/16", "3fff::/20"]
        .map(|network| network.parse().expect("a valid network"))
});

pub fn is_public_page(url: &Url) -> bool {
    let public = match url.host() {
        Some(Host::Domain(name)) => !is_private_name(name),
        Some(Host::Ipv4(address)) => is_public_address(address.into()),
        Some(Host::Ipv6(address)) => is_public_address(address.into()),
        None => false,
    };

    public && matches!(url.scheme(), "http" | "https")
}

pub fn is_public_address(address: IpAddr) -> bool {
    let address = address.to_canonical();
    let reachable = match address {
        IpAddr::V4(_) => true,
        IpAddr::V6(address) => GLOBAL_UNICAST.contains(address) && !is_isatap(address),
    };

    reachable
        && IpNetwork::from(address).is_global()
        && !REFUSED.iter().any(|network| network.contains(address))
}

fn is_private_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');

    PRIVATE_NAMES.iter().any(|private| {
        name.strip_suffix(private).is_some_and(|parent| parent.is_empty() || parent.ends_with('.'))
    })
}

fn is_isatap(address: Ipv6Addr) -> bool {
    let [_, _, _, _, scope, marker, _, _] = address.segments();
    matches!(scope, 0 | 0x200) && marker == 0x5efe
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_pages_are_allowed() {
        for url in [
            "http://127.0.0.1/",
            "http://2130706433/",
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
            "http://localhost:8080/",
            "http://LOCALHOST./",
            "http://app.localhost/",
            "http://printer.local/",
            "http://metadata.google.internal/",
            "file:///etc/passwd",
            "about:blank",
            "data:text/html,hello",
        ] {
            assert!(!is_public_page(&Url::parse(url).unwrap()), "{url}");
        }
        for url in [
            "https://93.184.216.34/",
            "https://[2606:4700:4700::1111]/",
            "https://example.com/",
            "https://notlocalhost.example/",
            "https://thelocal.example/",
            "https://mylocal/",
        ] {
            assert!(is_public_page(&Url::parse(url).unwrap()), "{url}");
        }
    }
}
