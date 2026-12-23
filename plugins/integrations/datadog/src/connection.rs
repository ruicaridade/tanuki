use std::sync::LazyLock;

use garde::Validate;
use regex::Regex;
use reqwest::header::HeaderValue;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tanuki::secrets::Password;

use crate::errors::DatadogError;

static QUOTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\\.|"(?:[^"\\]|\\.)*""#).expect("a valid pattern"));
static NAMED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\w@./])(service|env):").expect("a valid pattern"));

text!(pub TagValue(1..=200) matching r"^[A-Za-z0-9_.:/-]+$");

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct Key(HeaderValue);

impl Key {
    pub fn header(&self) -> HeaderValue {
        self.0.clone()
    }
}

impl TryFrom<SecretString> for Key {
    type Error = &'static str;

    fn try_from(key: SecretString) -> Result<Self, Self::Error> {
        let key = key.expose_secret();
        let printable = !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic());
        let header = HeaderValue::from_str(key).ok().filter(|_| printable);
        let mut header = header.ok_or("must be printable ASCII with no spaces")?;

        header.set_sensitive(true);
        Ok(Self(header))
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct DatadogCredential {
    #[schemars(with = "Password", description = "An API key of the Datadog organization")]
    pub api_key: Key,
    #[schemars(
        with = "Password",
        description = "An application key, ideally a service account's, scoped to read-only permissions"
    )]
    pub application_key: Key,
}

#[schema]
#[derive(Default)]
pub enum DatadogSite {
    #[default]
    #[serde(rename = "datadoghq.com")]
    #[strum(serialize = "datadoghq.com")]
    Us1,
    #[serde(rename = "us3.datadoghq.com")]
    #[strum(serialize = "us3.datadoghq.com")]
    Us3,
    #[serde(rename = "us5.datadoghq.com")]
    #[strum(serialize = "us5.datadoghq.com")]
    Us5,
    #[serde(rename = "datadoghq.eu")]
    #[strum(serialize = "datadoghq.eu")]
    Eu1,
    #[serde(rename = "ap1.datadoghq.com")]
    #[strum(serialize = "ap1.datadoghq.com")]
    Ap1,
    #[serde(rename = "ap2.datadoghq.com")]
    #[strum(serialize = "ap2.datadoghq.com")]
    Ap2,
    #[serde(rename = "uk1.datadoghq.com")]
    #[strum(serialize = "uk1.datadoghq.com")]
    Uk1,
    #[serde(rename = "ddog-gov.com")]
    #[strum(serialize = "ddog-gov.com")]
    Gov,
}

#[schema]
pub struct DatadogSettings {
    #[serde(default)]
    #[schemars(description = "The Datadog site the organization is hosted on")]
    pub site: DatadogSite,
}

#[schema]
pub struct DatadogBotSettings {
    #[schemars(description = "Service the bot searches unless it names another")]
    pub service: Option<TagValue>,
    #[schemars(description = "Environment the bot searches unless it names another")]
    pub env: Option<TagValue>,
}

impl DatadogBotSettings {
    pub fn scope(&self, query: &str) -> Result<String, DatadogError> {
        let query = query.trim();
        let unquoted = QUOTED.replace_all(query, " ");
        let named: Vec<&str> =
            NAMED.captures_iter(&unquoted).map(|found| found.extract::<1>().1[0]).collect();
        let added: Vec<String> = [("service", &self.service), ("env", &self.env)]
            .into_iter()
            .filter(|(tag, _)| !named.contains(tag))
            .filter_map(|(tag, value)| Some(format!("{tag}:\"{}\"", value.as_ref()?)))
            .collect();
        let added = added.join(" ");

        Ok(match (query, added.as_str()) {
            ("" | "*", "") => "*".to_owned(),
            ("" | "*", _) => added,
            (_, "") => query.to_owned(),
            _ if !balanced(&unquoted) => return Err(DatadogError::Unbalanced),
            _ => format!("{added} ({query})"),
        })
    }
}

fn balanced(unquoted: &str) -> bool {
    let depth = unquoted.chars().try_fold(0_usize, |depth, character| match character {
        '(' => Some(depth + 1),
        ')' => depth.checked_sub(1),
        '"' | '\\' => None,
        _ => Some(depth),
    });

    depth == Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scoped(query: &str) -> Option<String> {
        let defaults = DatadogBotSettings { service: "shop".parse().ok(), env: None };
        defaults.scope(query).ok()
    }

    #[test]
    fn a_query_stays_inside_the_default_scope() {
        assert_eq!(scoped("(a OR b) c").unwrap(), r#"service:"shop" ((a OR b) c)"#);
        assert_eq!(scoped(r#"")" \("#).unwrap(), r#"service:"shop" (")" \()"#);

        for escaping in ["a) OR (b", "a)", "(a", r#"a ""#, r"a \"] {
            assert_eq!(scoped(escaping), None, "{escaping}");
        }
    }
}
