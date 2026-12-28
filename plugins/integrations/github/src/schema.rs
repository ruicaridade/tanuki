use std::collections::BTreeSet;

use garde::Validate;
use octocrab::auth::EncodingKey;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tanuki_plugin::protocol::{PluginBot, PluginConnection, PluginContext};
use tanuki_plugin::{Refusal, Result, parse};
use uuid::Uuid;

use crate::text::text;

pub type JsonObject = Map<String, Value>;

const OWNER: &str = "Organization or user the GitHub App is installed on";
const REPOSITORY: &str = "Repository name within the connection's owner, as tanuki for owner/tanuki";
const BRANCH: &str = "Unqualified branch name, as scout/fix-login";
const NUMBER: &str = "Issue or pull request number";
const PATH: &str = "File path relative to the repository root";

text!(Owner(1..=39) matching r"^[A-Za-z0-9][A-Za-z0-9-]*$");
text!(RepositoryName(1..=100) matching r"^(\.{0,2}[A-Za-z0-9_-]|\.{3})[A-Za-z0-9._-]*$");
text!(Branch(1..=200) matching r"^[A-Za-z0-9._/-]+$");
text!(BranchPrefix(2..=101) matching r"^[A-Za-z0-9._-][A-Za-z0-9._/-]*/$");
text!(CommitSha(40..=40) matching r"^[0-9a-f]+$");
text!(FilePath(1..=1000) matching r"^[^/\x00][^\x00]*$");
text!(Title(1..=256));
text!(Prose(1..=65000));
text!(ManifestCode(1..=200) matching r"^[A-Za-z0-9_-]+$");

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

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GithubCredential {
    #[garde(range(min = 1))]
    pub app_id: u64,
    pub private_key: PrivateKey,
    #[serde(rename = "slug")]
    _slug: Option<String>,
    #[serde(rename = "webhook_secret")]
    _webhook_secret: Option<SecretString>,
    #[serde(rename = "client_id")]
    _client_id: Option<String>,
    #[serde(rename = "client_secret")]
    _client_secret: Option<SecretString>,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GithubConnectionSettings {
    pub owner: Owner,
    pub bot_id: Uuid,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct GithubBotSettings {
    #[serde(default)]
    pub approvals: bool,
    #[serde(default = "yes")]
    pub draft_only: bool,
    pub branch_prefix: Option<BranchPrefix>,
    pub repositories: Option<BTreeSet<RepositoryName>>,
}

pub struct Assignment {
    pub connection_id: Uuid,
    pub settings: GithubConnectionSettings,
    pub bot_settings: GithubBotSettings,
    pub branch_prefix: String,
}

impl Assignment {
    pub fn read(bot: &PluginBot, held: &PluginConnection) -> Result<Option<Self>> {
        let settings: GithubConnectionSettings = parse(Value::Object(held.settings.clone()))?;
        let bot_settings: GithubBotSettings = parse(Value::Object(held.bot_settings.clone()))?;

        if settings.bot_id != bot.id {
            return Ok(None);
        }

        let branch_prefix = match &bot_settings.branch_prefix {
            Some(prefix) => prefix.to_string(),
            None => format!("{}/", bot.name),
        };
        Ok(Some(Self { connection_id: held.id, settings, bot_settings, branch_prefix }))
    }

    pub fn allows(&self, repository: &RepositoryName) -> bool {
        self.bot_settings.repositories.as_ref().is_none_or(|allowed| allowed.contains(repository))
    }
}

pub fn normalized<T>(arguments: JsonObject) -> Result<(T, JsonObject)>
where
    T: DeserializeOwned + Serialize + Validate<Context = ()>,
{
    let input: T = parse(Value::Object(arguments))?;
    let mut normalized: JsonObject =
        serde_json::to_value(&input).and_then(serde_json::from_value).map_err(Refusal::permanent)?;
    normalized.retain(|_, value| !value.is_null());
    Ok((input, normalized))
}

pub fn held(context: &PluginContext) -> Result<&PluginConnection> {
    context.connection.as_ref().ok_or_else(|| Refusal::refused("GitHub needs a connection"))
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct CommentPost {
    pub repository: RepositoryName,
    #[garde(range(min = 1))]
    pub number: u64,
    pub body: Prose,
}

#[derive(Deserialize, Serialize)]
pub struct Binding {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    #[serde(flatten)]
    versions: JsonObject,
}

#[derive(Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct CommentRequested {
    pub binding: Binding,
    pub draft: CommentPost,
}

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewMethod {
    Create,
}

#[derive(Clone, Copy, Deserialize, JsonSchema, Serialize)]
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

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct FileAddition {
    #[schemars(description = PATH)]
    pub path: FilePath,
    #[schemars(description = "Base64-encoded file contents")]
    pub contents: String,
}

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct FileDeletion {
    #[schemars(description = PATH)]
    pub path: FilePath,
}

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct FileChanges {
    #[serde(default)]
    pub additions: Vec<FileAddition>,
    #[serde(default)]
    pub deletions: Vec<FileDeletion>,
}

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct CommitMessage {
    pub headline: Prose,
    #[serde(default)]
    pub body: String,
}

#[derive(Deserialize, JsonSchema, Serialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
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

#[derive(Deserialize, Serialize)]
pub struct CommitDetail {
    pub oid: String,
    pub url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupStart {
    pub owner: Option<Owner>,
    #[serde(default)]
    pub personal: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetupCallback {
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
