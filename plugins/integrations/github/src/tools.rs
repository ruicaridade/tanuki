use tanuki::prelude::*;

use crate::account::GithubAccount;
use crate::events::CommitCreated;
use crate::schema::{CommitChanges, CommitDetail};

pub struct GithubTool {
    account: Arc<GithubAccount>,
}

#[tools("github")]
impl GithubTool {
    pub fn new(account: Arc<GithubAccount>) -> Self {
        Self { account }
    }

    #[tool("Call GitHub createCommitOnBranch with additions, deletions and the expected head SHA.")]
    async fn github_create_commit_on_branch(
        &self,
        context: &ToolContext,
        changes: CommitChanges,
    ) -> Result<CommitDetail> {
        let commit = self.account.commit(&changes).await?;
        let created = CommitCreated {
            bot_id: context.bot.id,
            connection_id: self.account.connection.id,
            repository: format!("{}/{}", changes.owner, changes.repo),
            branch: changes.branch.into_inner(),
            sha: commit.oid.clone(),
            url: commit.url.clone(),
        };

        context.events.emit(created).await?;
        Ok(commit)
    }
}
