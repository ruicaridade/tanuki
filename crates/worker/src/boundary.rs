use std::io;
use std::path::Path;
use std::thread;

#[cfg(feature = "bedrock")]
use tracing::warn;

const SYSTEM_PATHS: [&str; 40] = [
    "/bin",
    "/lib",
    "/lib32",
    "/lib64",
    "/nix/store",
    "/sbin",
    "/usr",
    "/etc/ca-certificates",
    "/etc/crypto-policies",
    "/etc/fonts",
    "/etc/gai.conf",
    "/etc/gitconfig",
    "/etc/group",
    "/etc/host.conf",
    "/etc/hosts",
    "/etc/ld.so.cache",
    "/etc/ld.so.conf",
    "/etc/ld.so.conf.d",
    "/etc/localtime",
    "/etc/mime.types",
    "/etc/nsswitch.conf",
    "/etc/os-release",
    "/etc/passwd",
    "/etc/pki/ca-trust",
    "/etc/pki/tls/cert.pem",
    "/etc/pki/tls/certs",
    "/etc/pki/tls/openssl.cnf",
    "/etc/protocols",
    "/etc/python3",
    "/etc/python3.11",
    "/etc/python3.12",
    "/etc/python3.13",
    "/etc/python3.14",
    "/etc/resolv.conf",
    "/etc/services",
    "/etc/ssl/cert.pem",
    "/etc/ssl/certs",
    "/etc/ssl/openssl.cnf",
    "/etc/terminfo",
    "/etc/timezone",
];
const DEVICES: [&str; 5] = ["/dev/full", "/dev/null", "/dev/random", "/dev/urandom", "/dev/zero"];

pub fn within<Value: Send, Failure: From<io::Error> + Send>(
    readable: &[&Path],
    writable: &[&Path],
    work: impl FnOnce() -> Result<Value, Failure> + Send,
) -> Result<Value, Failure> {
    let confined = || {
        restrict(readable, writable)?;
        work()
    };

    thread::scope(|threads| threads.spawn(confined).join())
        .unwrap_or_else(|_| Err(io::Error::other("the confined thread failed").into()))
}

#[cfg(feature = "bedrock")]
pub fn warn_of_gaps() {
    let gaps = thread::spawn(|| restrict(&[], &[])).join().ok().and_then(Result::ok);

    match gaps.unwrap_or_else(|| vec!["reach whatever the worker can"]) {
        gaps if gaps.is_empty() => {}
        gaps => {
            warn!("this kernel's Landlock can't fully confine a bot, whose commands can {}", gaps.join(", "))
        }
    }
}

#[cfg(target_os = "linux")]
fn restrict(readable: &[&Path], writable: &[&Path]) -> io::Result<Vec<&'static str>> {
    use landlock::{
        ABI, Access, AccessFs, LandlockStatus, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetError,
        RulesetStatus, Scope, path_beneath_rules,
    };

    let read = AccessFs::from_read(ABI::V9);
    let write = AccessFs::from_all(ABI::V9);
    let system = SYSTEM_PATHS.iter().map(Path::new).chain(readable.iter().copied());
    let own = DEVICES.iter().map(Path::new).chain(writable.iter().copied());

    let enforce = || -> Result<_, RulesetError> {
        Ruleset::default()
            .handle_access(write)?
            .scope(Scope::from_all(ABI::V9))?
            .create()?
            .add_rules(path_beneath_rules(system, read))?
            .add_rules(path_beneath_rules(own, write))?
            .restrict_self()
    };
    let enforced = enforce().map_err(io::Error::other)?;

    let version = match enforced.landlock {
        LandlockStatus::Available { effective_abi, .. } if enforced.ruleset != RulesetStatus::NotEnforced => {
            effective_abi
        }
        _ => return Ok(vec!["reach whatever the worker can"]),
    };
    let gaps = [
        (ABI::V3, "empty any file the worker may change"),
        (ABI::V6, "signal the worker's processes"),
        (ABI::V9, "connect to any Unix socket the worker may use"),
    ];

    Ok(gaps.into_iter().filter(|(needed, _)| version < *needed).map(|(_, gap)| gap).collect())
}

#[cfg(not(target_os = "linux"))]
fn restrict(_: &[&Path], _: &[&Path]) -> io::Result<Vec<&'static str>> {
    Ok(vec!["reach whatever the worker can"])
}
