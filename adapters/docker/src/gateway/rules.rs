use std::net::IpAddr;

use ipnet::Ipv4Net;

use crate::facts::HostFacts;

const NEVER_PUBLIC: [&str; 15] = [
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "168.63.129.16/32",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.0.0.0/24",
    "192.0.2.0/24",
    "192.88.99.0/24",
    "192.168.0.0/16",
    "198.18.0.0/15",
    "198.51.100.0/24",
    "203.0.113.0/24",
    "224.0.0.0/3",
];

pub fn closed_networks(facts: &HostFacts, blocked: &[Ipv4Net]) -> Vec<Ipv4Net> {
    let never = NEVER_PUBLIC.iter().filter_map(|network| network.parse().ok());
    let host = facts.addresses.iter().filter_map(|address| match address {
        IpAddr::V4(address) => Some(Ipv4Net::from(*address)),
        IpAddr::V6(_) => None,
    });

    let all = never.chain(host).chain(facts.networks.iter().copied()).chain(blocked.iter().copied());
    Ipv4Net::aggregate(&all.collect())
}

pub fn ruleset(outside: &str, closed: Option<&[Ipv4Net]>) -> String {
    let everything = [Ipv4Net::default()];
    let closed = closed.unwrap_or(&everything);
    let closed: Vec<String> = closed.iter().map(ToString::to_string).collect();
    let closed = closed.join(", ");

    format!(
        r#"table inet tanuki
delete table inet tanuki
table inet tanuki {{
  set closed {{
    type ipv4_addr
    flags interval
    elements = {{ {closed} }}
  }}
  set busy {{
    type ipv4_addr
    flags dynamic
    size 256
  }}
  chain arriving {{
    type filter hook prerouting priority -300; policy accept;
    meta nfproto ipv6 drop
    iifname != {{ "lo", "{outside}" }} ip saddr != 198.18.0.0/15 drop
    iifname != {{ "lo", "{outside}" }} fib saddr . iif oif missing drop
    iifname "{outside}" ip saddr 198.18.0.0/15 drop
  }}
  chain input {{
    type filter hook input priority 0; policy drop;
    iifname "lo" accept
    ct state established,related accept
    ip saddr 198.18.0.0/16 ip daddr 198.18.0.0/16 fib daddr . iif type local meta l4proto {{ tcp, udp }} th dport 53 accept
  }}
  chain forward {{
    type filter hook forward priority 0; policy drop;
    oifname "{outside}" ip daddr @closed drop
    iifname "{outside}" ip saddr @closed drop
    iifname "{outside}" ip ttl {{ 63, 127, 254 }} drop
    iifname "{outside}" ct state established,related accept
    oifname "{outside}" ip saddr 198.18.0.0/16 ct state established,related accept
    oifname "{outside}" ip saddr 198.18.0.0/16 ct state new add @busy {{ ip saddr ct count over 1024 }} drop
    oifname "{outside}" ip saddr 198.18.0.0/16 ct state new accept
  }}
  chain leaving {{
    type nat hook postrouting priority 100; policy accept;
    oifname "{outside}" ip saddr 198.18.0.0/16 masquerade
  }}
}}
"#
    )
}
