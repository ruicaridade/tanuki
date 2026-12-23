use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use octocrab::Octocrab;
use octocrab::auth::create_jwt;
use octocrab::models::AppId;
use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use reqwest::redirect::Policy;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tanuki::clock::utc_now;
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tokio::sync::Mutex;

use crate::Github;
use crate::errors::GithubError;
use crate::schema::{
    CommentInput, CommitChanges, CommitDetail, GithubCredential, ManifestCode, Owner, RepositoryName,
};
use crate::settings::GithubSettings;

const NOT_FOUND: u16 = 404;
const MEDIA_TYPE: &str = "application/vnd.github+json";
const TOKEN_SLACK: TimeDelta = TimeDelta::minutes(2);
const COMMIT: &str = "mutation($input: CreateCommitOnBranchInput!) {
  createCommitOnBranch(input: $input) { commit { oid url } }
}";

type Answer<T> = std::result::Result<T, GithubError>;

#[derive(Clone, PartialEq, Eq, Hash)]
struct InstallationKey {
    connection_id: Uuid,
    app_id: u64,
    owner: String,
}

impl InstallationKey {
    fn of(connection: &ActiveConnection<Github>) -> Self {
        Self {
            connection_id: connection.id,
            app_id: connection.credential.app_id,
            owner: connection.settings.owner.to_lowercase(),
        }
    }
}

struct Installation {
    id: u64,
    tokens: Mutex<HashMap<TokenRequest, AccessToken>>,
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize)]
pub struct TokenRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repositories: Option<BTreeSet<RepositoryName>>,
    pub permissions: BTreeMap<&'static str, &'static str>,
}

#[derive(Clone, Deserialize)]
struct AccessToken {
    token: SecretString,
    expires_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct Account {
    pub login: String,
}

#[derive(Deserialize)]
struct ListedInstallation {
    id: u64,
    account: Option<Account>,
}

#[derive(Deserialize)]
pub struct CreatedApp {
    pub id: u64,
    pub slug: String,
    pub pem: SecretString,
    pub webhook_secret: Option<SecretString>,
    pub client_id: Option<String>,
    pub client_secret: Option<SecretString>,
    pub owner: Account,
}

#[derive(Deserialize)]
struct Repository {
    default_branch: String,
}

#[derive(Deserialize)]
pub struct Comment {
    pub id: u64,
    pub html_url: String,
}

#[derive(Deserialize)]
struct Committed {
    data: Option<CommitData>,
    #[serde(default)]
    errors: Vec<octocrab::GraphqlError>,
}

#[derive(Deserialize)]
struct CommitData {
    #[serde(rename = "createCommitOnBranch")]
    created: Option<CreatedCommit>,
}

#[derive(Deserialize)]
struct CreatedCommit {
    commit: CommitDetail,
}

pub struct GithubApi {
    rest: Octocrab,
    graphql: Octocrab,
    graphql_url: String,
    margin: TimeDelta,
    installations: Mutex<HashMap<InstallationKey, Arc<Installation>>>,
}

impl GithubApi {
    pub fn new(settings: &GithubSettings, turn_timeout: TimeDelta) -> Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs_f64(settings.timeout))
            .redirect(Policy::none())
            .default_headers(HeaderMap::from_iter([(ACCEPT, HeaderValue::from_static(MEDIA_TYPE))]))
            .build()?;
        let client = |url: &str| -> octocrab::Result<Octocrab> {
            Octocrab::builder().base_uri(url)?.build_with_reqwest(http.clone())
        };

        Ok(Self {
            rest: client(&settings.api_url).map_err(Unexpected::new)?,
            graphql: client(&settings.graphql_url).map_err(Unexpected::new)?,
            graphql_url: settings.graphql_url.clone(),
            margin: turn_timeout + TOKEN_SLACK,
            installations: Mutex::default(),
        })
    }

    pub async fn convert_manifest(&self, code: &ManifestCode) -> Answer<CreatedApp> {
        let route = format!("/app-manifests/{code}/conversions");
        let created = self.rest.post(route, None::<&()>).await;
        created.map_err(|error| GithubError::failed("create the GitHub App", error))
    }

    pub async fn find_installation(&self, credential: &GithubCredential, owner: &Owner) -> Answer<u64> {
        let listed: Vec<ListedInstallation> = as_app(&self.rest, credential)?
            .get("/app/installations", Some(&[("per_page", 100)]))
            .await
            .map_err(|error| GithubError::failed("list the app's installations", error))?;
        let installed = |found: &ListedInstallation| {
            found.account.as_ref().is_some_and(|account| account.login.eq_ignore_ascii_case(owner))
        };

        let found = listed.into_iter().find(installed);
        Ok(found.ok_or_else(|| GithubError::NotInstalled { owner: owner.to_string() })?.id)
    }

    pub async fn token(
        &self,
        connection: &ActiveConnection<Github>,
        request: TokenRequest,
    ) -> Answer<SecretString> {
        let key = InstallationKey::of(connection);
        let known = self.installations.lock().await.get(&key).cloned();

        if let Some(installation) = known {
            match self.issue(connection, &installation, &request).await {
                Err(error) if error.status() == Some(NOT_FOUND) => {
                    self.installations.lock().await.remove(&key);
                }
                issued => return issued,
            }
        }

        let id = self.find_installation(&connection.credential, &connection.settings.owner).await?;
        let installation = Arc::new(Installation { id, tokens: Mutex::default() });
        self.installations.lock().await.insert(key, installation.clone());
        self.issue(connection, &installation, &request).await
    }

    pub async fn forget(
        &self,
        connection: &ActiveConnection<Github>,
        request: &TokenRequest,
        refused: &SecretString,
    ) {
        let key = InstallationKey::of(connection);
        let Some(installation) = self.installations.lock().await.get(&key).cloned() else {
            return;
        };

        let mut tokens = installation.tokens.lock().await;

        if tokens.get(request).is_some_and(|held| held.token.expose_secret() == refused.expose_secret()) {
            tokens.remove(request);
        }
    }

    pub async fn default_branch(
        &self,
        token: SecretString,
        owner: &Owner,
        repository: &str,
    ) -> Answer<String> {
        let action = "read default branch";
        let route = format!("/repos/{owner}/{repository}");
        let found: Repository = as_installation(&self.rest, token, action)?
            .get(route, None::<&()>)
            .await
            .map_err(|error| GithubError::failed(action, error))?;
        Ok(found.default_branch)
    }

    pub async fn comment(&self, token: SecretString, comment: &CommentInput) -> Answer<Comment> {
        let action = "post the comment";
        let CommentInput { owner, repo, issue_number, body } = comment;
        let route = format!("/repos/{owner}/{repo}/issues/{issue_number}/comments");
        let posted =
            as_installation(&self.rest, token, action)?.post(route, Some(&json!({ "body": body }))).await;
        posted.map_err(|error| GithubError::failed(action, error))
    }

    pub async fn commit(&self, token: SecretString, changes: &CommitChanges) -> Answer<CommitDetail> {
        let action = "create the commit";
        let input = json!({
            "branch": {
                "repositoryNameWithOwner": format!("{}/{}", changes.owner, changes.repo),
                "branchName": changes.branch,
            },
            "expectedHeadOid": changes.expected_head_oid,
            "message": changes.message,
            "fileChanges": changes.file_changes,
        });
        let answer: Committed = as_installation(&self.graphql, token, action)?
            .post(&self.graphql_url, Some(&json!({ "query": COMMIT, "variables": { "input": input } })))
            .await
            .map_err(|error| GithubError::failed(action, error))?;

        match answer.data.and_then(|data| data.created) {
            Some(created) if answer.errors.is_empty() => Ok(created.commit),
            _ => {
                let reasons: Vec<String> = answer.errors.into_iter().map(|error| error.message).collect();
                let reason =
                    if reasons.is_empty() { "no commit came back".to_owned() } else { reasons.join("; ") };
                Err(GithubError::Api { action, status: 200, reason })
            }
        }
    }

    async fn issue(
        &self,
        connection: &ActiveConnection<Github>,
        installation: &Installation,
        request: &TokenRequest,
    ) -> Answer<SecretString> {
        let mut tokens = installation.tokens.lock().await;

        if let Some(held) = tokens.get(request).filter(|held| held.expires_at - self.margin > utc_now()) {
            return Ok(held.token.clone());
        }

        let route = format!("/app/installations/{}/access_tokens", installation.id);
        let issued: AccessToken = as_app(&self.rest, &connection.credential)?
            .post(route, Some(request))
            .await
            .map_err(|error| GithubError::failed("issue an installation token", error))?;

        tokens.insert(request.clone(), issued.clone());
        Ok(issued.token)
    }
}

fn as_app(client: &Octocrab, credential: &GithubCredential) -> Answer<Octocrab> {
    let token = create_jwt(AppId(credential.app_id), &credential.private_key.0)
        .map_err(|_| GithubError::Credential)?;
    client.user_access_token(token).map_err(|_| GithubError::Credential)
}

fn as_installation(client: &Octocrab, token: SecretString, action: &'static str) -> Answer<Octocrab> {
    let token = token.expose_secret().to_owned();
    client.user_access_token(token).map_err(|error| GithubError::failed(action, error))
}
