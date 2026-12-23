use garde::Validate;
use serde::Deserialize;

use crate::schema::Owner;

#[derive(Clone, Deserialize, Validate)]
#[garde(allow_unvalidated)]
pub struct GithubSettings {
    #[serde(default)]
    pub owner: Option<Owner>,
    #[serde(default = "GithubSettings::api_url")]
    pub api_url: String,
    #[serde(default = "GithubSettings::graphql_url")]
    pub graphql_url: String,
    #[serde(default = "GithubSettings::web_url")]
    pub web_url: String,
    #[serde(default = "GithubSettings::mcp_url")]
    pub mcp_url: Option<String>,
    #[serde(default = "GithubSettings::mcp_toolsets")]
    pub mcp_toolsets: String,
    #[serde(default = "GithubSettings::timeout")]
    #[garde(range(min = 0.001))]
    pub timeout: f64,
}

impl GithubSettings {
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
