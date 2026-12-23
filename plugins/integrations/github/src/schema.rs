use std::collections::BTreeSet;

use garde::Validate;
use octocrab::auth::EncodingKey;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use tanuki::prelude::*;
use tanuki::schema::text::text;
use tanuki::secrets::Password;
use utoipa::IntoParams;

const OWNER: &str = "Organization or user the GitHub App is installed on";
const REPOSITORY: &str = "Repository name within the connection's owner, as tanuki for owner/tanuki";
const BRANCH: &str = "Unqualified branch name, as scout/fix-login";
const NUMBER: &str = "Issue or pull request number";
const PATH: &str = "File path relative to the repository root";

text!(pub Owner(1..=39) matching r"^[A-Za-z0-9][A-Za-z0-9-]*$");
text!(pub RepositoryName(1..=100) matching r"^(\.{0,2}[A-Za-z0-9_-]|\.{3})[A-Za-z0-9._-]*$");
text!(pub Branch(1..=200) matching r"^[A-Za-z0-9._/-]+$");
text!(pub BranchPrefix(2..=101) matching r"^[A-Za-z0-9._-][A-Za-z0-9._/-]*/$");
text!(pub CommitSha(40..=40) matching r"^[0-9a-f]+$");
text!(pub FilePath(1..=1000) matching r"^[^/\x00][^\x00]*$");
text!(pub Title(1..=256));
text!(pub Prose(1..=65000));
text!(pub ManifestCode(1..=200) matching r"^[A-Za-z0-9_-]+$");

#[derive(Clone, Deserialize)]
#[serde(try_from = "SecretString")]
pub struct PrivateKey(pub EncodingKey);

impl TryFrom<SecretString> for PrivateKey {
    type Error = &'static str;

    fn try_from(pem: SecretString) -> Result<Self, Self::Error> {
        let key = EncodingKey::from_rsa_pem(pem.expose_secret().as_bytes());
        key.map(Self).map_err(|_| "must be the App's PEM private key")
    }
}

#[derive(Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GithubCredential {
    #[garde(range(min = 1))]
    pub app_id: u64,
    #[schemars(with = "Password")]
    pub private_key: PrivateKey,
    pub slug: Option<String>,
    #[schemars(with = "Option<Password>")]
    pub webhook_secret: Option<SecretString>,
    pub client_id: Option<String>,
    #[schemars(with = "Option<Password>")]
    pub client_secret: Option<SecretString>,
}

#[schema]
pub struct GithubConnectionSettings {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = "Id of the bot this GitHub App belongs to; an App is one bot's identity, \
        so no other bot may use this connection")]
    pub bot_id: Uuid,
}

#[schema]
pub struct GithubBotSettings {
    #[serde(default)]
    #[schemars(description = "Let the bot approve pull requests")]
    pub approvals: bool,
    #[serde(default = "yes")]
    #[schemars(description = "Open every pull request as a draft")]
    pub draft_only: bool,
    #[schemars(description = "Branches the bot may push to start with this; defaults to '<bot name>/'")]
    pub branch_prefix: Option<BranchPrefix>,
    #[schemars(
        description = "Repositories the bot may use; omit for every repository the app is installed on"
    )]
    pub repositories: Option<BTreeSet<RepositoryName>>,
}

#[schema]
pub struct CommentPost {
    #[schemars(description = REPOSITORY)]
    pub repository: RepositoryName,
    #[garde(range(min = 1))]
    #[schemars(description = NUMBER)]
    pub number: u64,
    pub body: Prose,
}

#[schema]
pub struct CommentInput {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = REPOSITORY)]
    pub repo: RepositoryName,
    #[garde(range(min = 1))]
    #[schemars(description = NUMBER)]
    pub issue_number: u64,
    pub body: Prose,
}

#[schema]
pub struct BranchCreate {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = REPOSITORY)]
    pub repo: RepositoryName,
    #[garde(custom(unqualified))]
    #[schemars(description = BRANCH)]
    pub branch: Branch,
    #[garde(inner(custom(unqualified)))]
    #[schemars(description = BRANCH)]
    pub from_branch: Option<Branch>,
}

#[schema]
pub struct PullRequestOpen {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = REPOSITORY)]
    pub repo: RepositoryName,
    #[garde(custom(unqualified))]
    #[schemars(description = BRANCH)]
    pub head: Branch,
    #[garde(custom(unqualified))]
    #[schemars(description = BRANCH)]
    pub base: Branch,
    pub title: Title,
    #[serde(default)]
    pub body: String,
    #[serde(default = "yes")]
    pub draft: bool,
}

#[schema]
pub enum ReviewMethod {
    Create,
}

#[schema]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewEvent {
    Comment,
    RequestChanges,
    Approve,
}

impl ReviewEvent {
    pub fn state(self) -> &'static str {
        match self {
            Self::Comment => "COMMENTED",
            Self::RequestChanges => "CHANGES_REQUESTED",
            Self::Approve => "APPROVED",
        }
    }
}

#[schema]
pub struct PullRequestReview {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = REPOSITORY)]
    pub repo: RepositoryName,
    pub method: ReviewMethod,
    #[serde(rename = "pullNumber")]
    #[garde(range(min = 1))]
    #[schemars(description = NUMBER)]
    pub number: u64,
    #[serde(rename = "commitID")]
    pub commit: CommitSha,
    pub event: ReviewEvent,
    #[serde(default)]
    #[garde(custom(summarized(self.event)))]
    pub body: String,
}

#[schema]
pub struct FileAddition {
    #[schemars(description = PATH)]
    pub path: FilePath,
    #[schemars(description = "Base64-encoded file contents")]
    pub contents: String,
}

#[schema]
pub struct FileDeletion {
    #[schemars(description = PATH)]
    pub path: FilePath,
}

#[schema]
pub struct FileChanges {
    #[serde(default)]
    pub additions: Vec<FileAddition>,
    #[serde(default)]
    pub deletions: Vec<FileDeletion>,
}

#[schema]
pub struct CommitMessage {
    pub headline: Prose,
    #[serde(default)]
    pub body: String,
}

#[schema]
pub struct CommitChanges {
    #[schemars(description = OWNER)]
    pub owner: Owner,
    #[schemars(description = REPOSITORY)]
    pub repo: RepositoryName,
    #[garde(custom(unqualified))]
    #[schemars(description = BRANCH)]
    pub branch: Branch,
    pub expected_head_oid: CommitSha,
    pub message: CommitMessage,
    pub file_changes: FileChanges,
}

#[schema]
pub struct CommitDetail {
    pub oid: String,
    pub url: String,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SetupStart {
    #[param(inline)]
    #[schemars(description = OWNER)]
    pub owner: Option<Owner>,
    #[serde(default)]
    pub personal: bool,
}

#[schema]
#[derive(IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SetupCallback {
    #[param(inline)]
    pub code: ManifestCode,
    pub state: String,
}

fn yes() -> bool {
    true
}

fn unqualified(branch: &Branch, (): &()) -> garde::Result {
    let qualified = ["refs/", "heads/", "/"].iter().any(|prefix| branch.starts_with(prefix));
    let malformed = branch.contains("..")
        || branch.ends_with('.')
        || branch.split('/').any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"));

    if qualified || malformed {
        return Err(garde::Error::new("use an unqualified branch name, as scout/fix-login"));
    }

    Ok(())
}

fn summarized(event: ReviewEvent) -> impl FnOnce(&String, &()) -> garde::Result {
    move |body, ()| match event {
        ReviewEvent::Comment | ReviewEvent::RequestChanges if body.trim().is_empty() => {
            Err(garde::Error::new("A summary is required"))
        }
        _ => Ok(()),
    }
}
