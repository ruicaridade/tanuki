use garde::Validate;
use serde::Deserialize;
use tanuki_plugin::{Refusal, Result};
use url::{Host, Url};

use crate::schema::Owner;

const PREFIX: &str = "TANUKI_GITHUB_";

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct GithubSettings {
    #[serde(default)]
    pub owner: Option<Owner>,
    #[serde(default = "GithubSettings::api_url")]
    #[garde(custom(secure))]
    pub api_url: String,
    #[serde(default = "GithubSettings::graphql_url")]
    #[garde(custom(secure))]
    pub graphql_url: String,
    #[serde(default = "GithubSettings::web_url")]
    #[garde(custom(secure))]
    pub web_url: String,
    #[serde(default = "GithubSettings::mcp_url")]
    #[garde(inner(custom(secure)))]
    pub mcp_url: Option<String>,
    #[serde(default = "GithubSettings::mcp_toolsets")]
    pub mcp_toolsets: String,
    #[serde(default = "GithubSettings::timeout")]
    #[garde(range(min = 0.001))]
    pub timeout: f64,
}

impl GithubSettings {
    pub fn load() -> Result<Self> {
        let settings: Self = envy::prefixed(PREFIX).from_env().map_err(Refusal::permanent)?;
        settings.validate().map_err(Refusal::permanent)?;
        Ok(settings)
    }

    pub fn web(&self) -> &str {
        self.web_url.trim_end_matches('/')
    }

    fn api_url() -> String {
        "https://api.github.com".to_owned()
    }

    fn graphql_url() -> String {
        "https://api.github.com/graphql".to_owned()
    }

    fn web_url() -> String {
        "https://github.com".to_owned()
    }

    fn mcp_url() -> Option<String> {
        Some("https://api.githubcopilot.com/mcp/".to_owned())
    }

    fn mcp_toolsets() -> String {
        "repos,issues,pull_requests,actions".to_owned()
    }

    fn timeout() -> f64 {
        30.0
    }
}

fn secure(address: &str, (): &()) -> garde::Result {
    let address = Url::parse(address).ok();
    let safe =
        address.is_some_and(|url| url.scheme() == "https" || (url.scheme() == "http" && is_local(&url)));

    if safe { Ok(()) } else { Err(garde::Error::new("must be an https address")) }
}

fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use garde::Validate;
    use serde_json::json;

    use super::GithubSettings;

    #[test]
    fn every_address_uses_https_except_on_this_machine() {
        for field in ["api_url", "graphql_url", "web_url", "mcp_url"] {
            let accepts = |address: &str| {
                let settings: GithubSettings = serde_json::from_value(json!({ field: address })).unwrap();
                settings.validate().is_ok()
            };

            for safe in
                ["https://github.example.org", "http://127.0.0.1:8080", "http://[::1]", "http://localhost"]
            {
                assert!(accepts(safe), "{field} {safe}");
            }

            for unsafe_address in
                ["http://github.example.org", "http://127.0.0.1.example.org", "ftp://localhost", "github"]
            {
                assert!(!accepts(unsafe_address), "{field} {unsafe_address}");
            }
        }
    }
}
