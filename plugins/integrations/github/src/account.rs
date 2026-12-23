use std::collections::BTreeMap;

use secrecy::SecretString;
use tanuki::plugin::integration::delivery_target;
use tanuki::prelude::*;
use tanuki::schema::permission::ArgumentRule;
use tanuki::turn::{IssueToken, ResourceFact};

use crate::client::{Comment, GithubApi, TokenRequest};
use crate::schema::{CommentInput, CommitChanges, CommitDetail};
use crate::{Github, NAME};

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
    pub connection: ActiveConnection<Github>,
    api: Dep<GithubApi>,
}

impl GithubAccount {
    pub fn new(api: Dep<GithubApi>, connection: ActiveConnection<Github>) -> Self {
        Self { connection, api }
    }

    pub fn repository_rules(&self) -> Vec<ArgumentRule> {
        let owner = self.connection.settings.owner.to_string();
        let repositories = self.connection.bot_settings.repositories.as_ref();
        let repositories = repositories.map(|names| names.iter().map(ToString::to_string));

        [Some(allowed("owner", [owner])), repositories.map(|names| allowed("repo", names))]
            .into_iter()
            .flatten()
            .collect()
    }

    pub async fn token(&self, access: TokenAccess) -> Result<SecretString> {
        let repositories = self.connection.bot_settings.repositories.clone();
        let request = TokenRequest { repositories, permissions: access.permissions() };
        Ok(self.api.token(&self.connection, request).await?)
    }

    pub fn issue_token(self: &Arc<Self>, access: TokenAccess) -> IssueToken {
        let account = self.clone();
        Arc::new(move || {
            let account = account.clone();
            Box::pin(async move { account.token(access).await })
        })
    }

    pub async fn default_branch(&self, repository: String) -> Result<ResourceFact> {
        let token = self.token(TokenAccess::Read).await?;
        let branch = self.api.default_branch(token, &self.connection.settings.owner, &repository).await?;
        Ok(ResourceFact { identity: repository, scope: branch, additional_scopes: Vec::new() })
    }

    pub async fn commit(&self, changes: &CommitChanges) -> Result<CommitDetail> {
        let token = self.token(TokenAccess::Write).await?;
        Ok(self.api.commit(token, changes).await?)
    }

    pub async fn comment(&self, comment: &CommentInput) -> Result<Comment> {
        let token = self.token(TokenAccess::Write).await?;
        Ok(self.api.comment(token, comment).await?)
    }
}

#[provider]
async fn delivery_account(scope: Scope, api: Dep<GithubApi>) -> Result<Arc<GithubAccount>> {
    let (_, connection) = delivery_target(NAME, &scope).await?;
    Ok(Arc::new(GithubAccount::new(api, connection)))
}

pub fn allowed(argument: &str, values: impl IntoIterator<Item = String>) -> ArgumentRule {
    ArgumentRule { argument: argument.to_owned(), values: Some(values.into_iter().collect()), prefix: None }
}

pub fn prefixed(argument: &str, prefix: &str) -> ArgumentRule {
    ArgumentRule { argument: argument.to_owned(), values: None, prefix: Some(prefix.to_owned()) }
}
