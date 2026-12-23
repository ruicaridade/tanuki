use std::io;
use std::net::SocketAddr;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tanuki_protocol::is_public_address;
use tokio::net::lookup_host;

pub struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> = lookup_host((name.as_str(), 0)).await?.collect();

            if addresses.is_empty() || !addresses.iter().all(|address| is_public_address(address.ip())) {
                let refusal = "the address isn't public";
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, refusal).into());
            }

            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}
