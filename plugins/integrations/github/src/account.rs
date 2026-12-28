use std::collections::BTreeMap;

use serde_json::Value;
use tanuki_plugin::protocol::{PluginBot, PluginConnection, PluginContext};
use tanuki_plugin::{Result, parse};

use crate::client::TokenRequest;
use crate::errors::GithubError;
use crate::schema::{Assignment, GithubCredential, JsonObject, held};

#[derive(Clone, Copy)]
pub enum TokenAccess {
    Read,
    Write,
}

impl TokenAccess {
    fn permissions(self) -> BTreeMap<&'static str, &'static str> {
        match self {
            Self::Read => BTreeMap::from([
                ("actions", "read"),
                ("checks", "read"),
                ("contents", "read"),
                ("issues", "read"),
                ("metadata", "read"),
                ("pull_requests", "read"),
                ("statuses", "read"),
            ]),
            Self::Write => BTreeMap::from([
                ("contents", "write"),
                ("issues", "write"),
                ("metadata", "read"),
                ("pull_requests", "write"),
            ]),
        }
    }
}

pub struct GithubAccount {
    pub assignment: Assignment,
    pub credential: GithubCredential,
}

impl GithubAccount {
    pub fn of(context: &PluginContext) -> Result<Option<Self>> {
        Self::read(&context.bot, held(context)?)
    }

    pub fn read(bot: &PluginBot, held: &PluginConnection) -> Result<Option<Self>> {
        let Some(assignment) = Assignment::read(bot, held)? else {
            return Ok(None);
        };

        Ok(Some(Self { assignment, credential: parse(Value::Object(held.credential.clone()))? }))
    }

    pub fn require(&self, tool: &str, arguments: &JsonObject, further: bool) -> Result<(), GithubError> {
        let Assignment { settings, bot_settings, .. } = &self.assignment;
        let given = |name: &str| arguments.get(name).and_then(Value::as_str);
        let is_owner = given("owner") == Some(&settings.owner);
        let is_allowed = bot_settings.repositories.as_ref().is_none_or(|allowed| {
            given("repo").is_some_and(|repository| allowed.iter().any(|name| **name == *repository))
        });

        if is_owner && is_allowed && further {
            Ok(())
        } else {
            Err(GithubError::Denied { tool: tool.to_owned() })
        }
    }

    pub fn owns(&self, branch: &str) -> bool {
        branch.starts_with(&self.assignment.branch_prefix)
    }

    pub fn token_request(&self, access: TokenAccess) -> TokenRequest {
        let repositories = self.assignment.bot_settings.repositories.clone();
        TokenRequest { repositories, permissions: access.permissions() }
    }
}
