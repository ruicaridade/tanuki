use std::sync::LazyLock;
use std::time::Duration;

use axum::http::uri::Scheme;
use axum::http::{Uri, header};
use backon::{ExponentialBuilder, Retryable};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioIo;
use moka::future::Cache;
use regex::Regex;
use reqwest::Url;
use reqwest::redirect::Policy;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::json;
use slack_morphism::api::*;
use slack_morphism::errors::{SlackClientError, SlackClientHttpProtocolError};
use slack_morphism::hyper_tokio::{SlackClientHyperConnector, SlackHyperClient};
use slack_morphism::multipart_form::{
    FileMultipartData, create_multipart_file_content, generate_multipart_boundary,
};
use slack_morphism::{
    ClientResult, SlackApiToken, SlackClient, SlackClientApiCallContext, SlackClientHttpApiUri,
    SlackClientHttpConnector, SlackMessageContent,
};
use tanuki_plugin::{Refusal, Result};
use tokio::time::timeout;
use tower::Service;
use tracing::Span;
use uuid::Uuid;

use crate::errors::{SlackApiError, answered};
use crate::events::Place;
use crate::files::{FILE_LIMIT, describe_size};
use crate::installations::Installation;
use crate::manifest::Manifest;
use crate::socket::Socket;
use crate::wire::{
    Acknowledged, AppCreation, BotInfo, Channel, ChannelInfo, File, FileInfo, ManifestUpdate, Member,
    MemberInfo, OpenedConnection, PostedMessage, ThreadMessage, ThreadPage, TokenOwner, TokenRotation,
    UploadSlot,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(30);
const RETRIES: usize = 2;
const CHANNEL_LIFETIME: Duration = Duration::from_secs(60);
const KNOWN_CHANNELS: u64 = 10_000;
const REPLIES_PAGE_SIZE: &str = "200";
const REPLIES_PAGE_LIMIT: usize = 10;
const REDIRECTS: usize = 5;
const SCOPES_HEADER: &str = "x-oauth-scopes";
const SLACK_HOST: &str = "slack.com";
const FILE_PATH: &str = "/files-pri/";
const ABSENT_APP: [&str; 2] = ["app_not_found", "invalid_app_id"];
const ABSENT_MEMBER: [&str; 3] = ["user_not_found", "users_not_found", "user_not_visible"];

type Answer<T = ()> = Result<T, SlackApiError>;

pub struct Upload<'a> {
    pub name: &'a str,
    pub content: &'a [u8],
    pub alt_text: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq)]
enum Call {
    Read,
    Write,
}

pub struct TokenIdentity {
    pub owner: TokenOwner,
    pub scopes: Vec<String>,
}

#[derive(Deserialize)]
struct Verdict {
    ok: bool,
    #[serde(flatten)]
    owner: TokenOwner,
}

pub struct SlackApi {
    address: String,
    streams: HttpsConnector<HttpConnector>,
    client: SlackHyperClient,
    downloads: reqwest::Client,
    channels: Cache<(Uuid, String), Channel>,
}

impl SlackApi {
    pub fn connect() -> Result<Self> {
        Self::reach(SlackClientHttpApiUri::SLACK_API_URI_STR)
    }

    pub fn reach(address: &str) -> Result<Self> {
        let mut http = HttpConnector::new();
        http.enforce_http(false);
        http.set_connect_timeout(Some(CONNECT_TIMEOUT));

        let secured = || {
            let secured = HttpsConnectorBuilder::new()
                .with_provider_and_native_roots(rustls::crypto::aws_lc_rs::default_provider())
                .map_err(Refusal::permanent)?;
            let encrypted = address.starts_with("https://");
            Ok::<_, Refusal>(if encrypted { secured.https_only() } else { secured.https_or_http() })
        };
        let streams = secured()?.enable_http1().wrap_connector(http.clone());
        let connector =
            SlackClientHyperConnector::with_connector(secured()?.enable_all_versions().wrap_connector(http));
        let within_slack = Policy::custom(|attempt| {
            if attempt.previous().len() > REDIRECTS || !is_slack(attempt.url()) {
                return attempt.stop();
            }

            attempt.follow()
        });
        let downloads = reqwest::Client::builder().timeout(DOWNLOAD_TIMEOUT).redirect(within_slack).build();

        Ok(Self {
            address: address.to_owned(),
            streams,
            client: SlackClient::new(connector.with_slack_api_url(address)),
            downloads: downloads.map_err(Refusal::permanent)?,
            channels: Cache::builder().max_capacity(KNOWN_CHANNELS).time_to_live(CHANNEL_LIFETIME).build(),
        })
    }

    pub async fn rotate_token(&self, refresh_token: &str) -> Answer<TokenRotation> {
        let span = Span::current();
        let params = [("refresh_token", Some(refresh_token))];
        let rotate = || {
            let context = SlackClientApiCallContext {
                rate_control_params: None,
                token: None,
                tracing_span: &span,
                is_sensitive_url: true,
            };
            self.client.http_api.connector.http_get("tooling.tokens.rotate", &params, context)
        };

        Ok(call(Call::Write, rotate).await?)
    }

    pub async fn create_app(&self, token: &SlackApiToken, manifest: &Manifest) -> Answer<AppCreation> {
        let body = json!({ "manifest": manifest.json(), "generate_app_token": true });
        Ok(self.post(token, "apps.manifest.create", &body).await?)
    }

    pub async fn update_app(
        &self,
        token: &SlackApiToken,
        app_id: &str,
        manifest: &Manifest,
    ) -> Answer<ManifestUpdate> {
        let body = json!({ "app_id": app_id, "manifest": manifest.json() });
        Ok(self.post(token, "apps.manifest.update", &body).await?)
    }

    pub async fn delete_app(&self, token: &SlackApiToken, app_id: &str) -> Answer {
        let deleted: ClientResult<Acknowledged> =
            self.post(token, "apps.manifest.delete", &json!({ "app_id": app_id })).await;

        match deleted {
            Err(SlackClientError::ApiError(answer)) if ABSENT_APP.contains(&&*answer.code) => Ok(()),
            deleted => Ok(deleted.map(|_| ())?),
        }
    }

    pub async fn set_icon(&self, token: &SlackApiToken, app_id: &str, image: &[u8]) -> Answer {
        let session = self.client.open_session(token);
        let uri = self.client.http_api.connector.create_method_uri_path("apps.icon.set")?;
        let (kind, body) = icon_form(app_id, image)?;
        let upload = || session.http_session_api.http_post_uri_binary(uri.clone(), kind.clone(), &body, None);

        let _: Acknowledged = call(Call::Write, upload).await?;
        Ok(())
    }

    pub async fn identify(&self, token: &str) -> Answer<TokenIdentity> {
        let location = format!("{}/auth.test", self.address);
        let response = self.downloads.post(location).bearer_auth(token).send().await.map_err(interrupted)?;
        let status = response.status();
        let scopes = response.headers().get(SCOPES_HEADER).and_then(|scopes| scopes.to_str().ok());
        let scopes = scopes.unwrap_or_default().split(',').map(|scope| scope.trim().to_owned()).collect();
        let body = response.text().await.map_err(interrupted)?;

        match serde_json::from_str::<Verdict>(&body) {
            Ok(Verdict { ok: true, owner }) => Ok(TokenIdentity { owner, scopes }),
            _ => Err(SlackApiError::answer(status, Some(&body))),
        }
    }

    pub async fn find_app_of_bot(&self, token: &SlackApiToken, bot_id: &str) -> Answer<String> {
        let found: BotInfo = self.get(token, "bots.info", [("bot", Some(bot_id))]).await?;
        Ok(found.bot.app_id)
    }

    pub async fn open_socket(&self, app_token: &SlackApiToken) -> Answer<Socket> {
        let opened: OpenedConnection = self.post(app_token, "apps.connections.open", &json!({})).await?;
        let address =
            opened.url.parse().map_err(|_| SlackApiError::unavailable("Slack sent no usable link"))?;
        let place = as_http(&address)?;

        if self.address.starts_with("https://") && !is_slack_host(place.host().unwrap_or_default()) {
            return Err(SlackApiError::unavailable("Slack sent a link to another site"));
        }

        let stream = timeout(CONNECT_TIMEOUT, self.streams.clone().call(place)).await;
        let stream = stream
            .map_err(|_| SlackApiError::unavailable("Slack didn't accept the connection in time"))?
            .map_err(|error| SlackApiError::unavailable(format!("Slack can't be reached: {error}")))?;
        Socket::open(address, TokioIo::new(stream)).await
    }

    pub async fn post_message(&self, token: &SlackApiToken, place: &Place, text: &str) -> Answer<String> {
        let message = SlackApiChatPostMessageRequest::new(place.channel_id.clone().into(), markdown(text))
            .opt_thread_ts(place.thread_ts.clone().map(Into::into))
            .with_unfurl_links(false)
            .with_unfurl_media(false);
        let posted: PostedMessage = self.post(token, "chat.postMessage", &message).await?;
        Ok(posted.ts)
    }

    pub async fn post_ephemeral(
        &self,
        token: &SlackApiToken,
        place: &Place,
        user_id: &str,
        text: &str,
    ) -> Answer {
        let message = SlackApiChatPostEphemeralRequest::new(
            place.channel_id.clone().into(),
            user_id.into(),
            markdown(text),
        )
        .opt_thread_ts(place.thread_ts.clone().map(Into::into));
        let _: Acknowledged = self.post(token, "chat.postEphemeral", &message).await?;
        Ok(())
    }

    pub async fn set_status(
        &self,
        token: &SlackApiToken,
        channel_id: &str,
        thread_ts: &str,
        status: &str,
    ) -> Answer {
        let status = SlackApiAssistantThreadsSetStatusRequest::new(
            channel_id.into(),
            status.to_owned(),
            thread_ts.into(),
        );
        let _: Acknowledged = self.post(token, "assistant.threads.setStatus", &status).await?;
        Ok(())
    }

    pub async fn add_reaction(
        &self,
        token: &SlackApiToken,
        channel_id: &str,
        ts: &str,
        name: &str,
    ) -> Answer {
        let reaction = SlackApiReactionsAddRequest::new(channel_id.into(), name.into(), ts.into());
        let _: Acknowledged = self.post(token, "reactions.add", &reaction).await?;
        Ok(())
    }

    pub async fn find_member(&self, token: &SlackApiToken, user_id: &str) -> Answer<Option<Member>> {
        let found: ClientResult<MemberInfo> = self.get(token, "users.info", [("user", Some(user_id))]).await;

        match found {
            Err(SlackClientError::ApiError(answer)) if ABSENT_MEMBER.contains(&&*answer.code) => Ok(None),
            found => Ok(Some(found?.user)),
        }
    }

    pub async fn find_member_by_email(&self, token: &SlackApiToken, email: &str) -> Answer<Member> {
        let found: MemberInfo = self.get(token, "users.lookupByEmail", [("email", Some(email))]).await?;
        Ok(found.user)
    }

    pub async fn read_file(&self, token: &SlackApiToken, file_id: &str) -> Answer<File> {
        let found: FileInfo = self.get(token, "files.info", [("file", Some(file_id))]).await?;
        Ok(found.file)
    }

    pub async fn check_history(&self, token: &SlackApiToken, channel_id: &str) -> Answer {
        let params = [("channel", Some(channel_id)), ("limit", Some("1"))];
        let _: Acknowledged = self.get(token, "conversations.history", params).await?;
        Ok(())
    }

    pub async fn list_replies(
        &self,
        token: &SlackApiToken,
        channel_id: &str,
        thread_ts: &str,
        oldest: Option<&str>,
        latest: &str,
    ) -> Answer<Vec<ThreadMessage>> {
        let mut messages = Vec::new();
        let mut cursor = String::new();

        for _ in 0..REPLIES_PAGE_LIMIT {
            let params = [
                ("channel", Some(channel_id)),
                ("ts", Some(thread_ts)),
                ("oldest", oldest),
                ("latest", Some(latest)),
                ("limit", Some(REPLIES_PAGE_SIZE)),
                ("cursor", Some(&*cursor).filter(|cursor| !cursor.is_empty())),
            ];
            let page: ThreadPage = self.get(token, "conversations.replies", params).await?;

            messages.extend(page.messages);
            cursor = page.response_metadata.map(|metadata| metadata.next_cursor).unwrap_or_default();

            if cursor.is_empty() {
                break;
            }
        }

        Ok(messages)
    }

    pub async fn upload_file(&self, token: &SlackApiToken, upload: Upload<'_>) -> Answer<String> {
        self.send_file(token, upload).await.map_err(|error| SlackApiError::from(error).before_posting())
    }

    pub async fn share_files(
        &self,
        token: &SlackApiToken,
        place: &Place,
        files: Vec<SlackApiFilesComplete>,
        comment: Option<&str>,
    ) -> Answer {
        let complete = SlackApiFilesCompleteUploadExternalRequest::new(files)
            .with_channel_id(place.channel_id.clone().into())
            .opt_thread_ts(place.thread_ts.clone().map(Into::into))
            .opt_initial_comment(comment.map(quiet));
        let _: Acknowledged = self.post(token, "files.completeUploadExternal", &complete).await?;
        Ok(())
    }

    pub async fn read_channel(&self, installed: &Installation, channel_id: &str) -> Answer<Channel> {
        let key = (installed.bot_id, channel_id.to_owned());

        if let Some(known) = self.channels.get(&key).await {
            return Ok(known);
        }

        let found: ChannelInfo =
            self.get(&installed.token, "conversations.info", [("channel", Some(channel_id))]).await?;
        self.channels.insert(key, found.channel.clone()).await;
        Ok(found.channel)
    }

    async fn send_file(&self, token: &SlackApiToken, upload: Upload<'_>) -> ClientResult<String> {
        let length = upload.content.len().to_string();
        let params =
            [("filename", Some(upload.name)), ("length", Some(&*length)), ("alt_txt", upload.alt_text)];
        let slot: UploadSlot = self.get(token, "files.getUploadURLExternal", params).await?;

        let session = self.client.open_session(token);
        let send = || {
            let kind = "application/octet-stream".to_owned();
            session.http_session_api.http_post_uri_binary(slot.upload_url.clone(), kind, upload.content, None)
        };
        let _: Acknowledged = call(Call::Write, send).await?;

        Ok(slot.file_id)
    }

    pub async fn download_file(&self, token: &SlackApiToken, url: &str) -> Answer<Vec<u8>> {
        let location = Url::parse(url).map_err(|_| SlackApiError::refused("the file link is malformed"))?;

        if !is_slack(&location) {
            return Err(SlackApiError::refused("it isn't a Slack file link"));
        }

        let request = self.downloads.get(location.clone()).bearer_auth(&token.token_value.0);
        let mut response = request.send().await.map_err(interrupted)?;

        if response.status() != reqwest::StatusCode::OK {
            let status = response.status().as_u16();
            return Err(SlackApiError::refused(format!("Slack answered the download with {status}")));
        }

        if is_sign_in_page(&location, &response) {
            let reason = "Slack sent a sign-in page instead of the file; the app may lack files:read";
            return Err(SlackApiError::refused(reason));
        }

        let too_large =
            || SlackApiError::refused(format!("it's larger than the {} limit", describe_size(FILE_LIMIT)));

        if response.content_length().is_some_and(|length| length > FILE_LIMIT) {
            return Err(too_large());
        }

        let mut content = Vec::new();

        while let Some(chunk) = response.chunk().await.map_err(interrupted)? {
            content.extend_from_slice(&chunk);

            if content.len() as u64 > FILE_LIMIT {
                return Err(too_large());
            }
        }

        Ok(content)
    }

    async fn get<T: DeserializeOwned + Send, const N: usize>(
        &self,
        token: &SlackApiToken,
        method: &str,
        params: [(&str, Option<&str>); N],
    ) -> ClientResult<T> {
        let session = self.client.open_session(token);
        call(Call::Read, || session.http_session_api.http_get(method, &params, None)).await
    }

    async fn post<T: DeserializeOwned + Send>(
        &self,
        token: &SlackApiToken,
        method: &str,
        body: &(impl Serialize + Send + Sync),
    ) -> ClientResult<T> {
        let session = self.client.open_session(token);
        call(Call::Write, || session.http_session_api.http_post(method, body, None)).await
    }
}

async fn call<T, F>(kind: Call, request: impl Fn() -> F) -> ClientResult<T>
where
    F: Future<Output = ClientResult<T>>,
{
    let attempt = || async {
        timeout(REQUEST_TIMEOUT, request()).await.unwrap_or_else(|elapsed| {
            let failure = SlackClientHttpProtocolError::new().with_cause(Box::new(elapsed));
            Err(SlackClientError::HttpProtocolError(failure))
        })
    };

    attempt
        .retry(ExponentialBuilder::default().with_max_times(RETRIES).with_jitter())
        .when(|error| match error {
            SlackClientError::RateLimitError(_) => true,
            error => kind == Call::Read && !answered(error),
        })
        .adjust(|error, pause| match error {
            SlackClientError::RateLimitError(limit) => {
                pause.map(|pause| limit.retry_after.unwrap_or(pause)).filter(|pause| *pause <= LONGEST_PAUSE)
            }
            _ => pause,
        })
        .await
}

fn as_http(address: &Uri) -> Answer<Uri> {
    let mut parts = address.clone().into_parts();
    parts.scheme = Some(match address.scheme_str() {
        Some("wss") => Scheme::HTTPS,
        Some("ws") => Scheme::HTTP,
        _ => return Err(SlackApiError::unavailable("Slack sent no link to a WebSocket")),
    });
    Uri::from_parts(parts).map_err(|_| SlackApiError::unavailable("Slack sent no usable link"))
}

fn icon_form(app_id: &str, image: &[u8]) -> ClientResult<(String, Vec<u8>)> {
    let boundary = generate_multipart_boundary();
    let file =
        FileMultipartData { name: "icon.png".to_owned(), content_type: "image/png".to_owned(), data: image };
    let fields = [("app_id", Some(app_id))];
    let unclosed = create_multipart_file_content(&fields, &boundary, Some(file))?;

    Ok((format!("multipart/form-data; boundary={boundary}"), [&unclosed[..], b"--\r\n"].concat()))
}

fn markdown(text: &str) -> SlackMessageContent {
    SlackMessageContent::new().with_markdown_text(quiet(text))
}

fn quiet(text: &str) -> String {
    static BROADCAST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<(!(?:channel|here|everyone|group|subteam\^))").expect("a valid pattern")
    });

    BROADCAST.replace_all(text, "<\u{2060}$1").into_owned()
}

fn interrupted(error: reqwest::Error) -> SlackApiError {
    SlackApiError::Unavailable {
        reason: format!("the connection to Slack was interrupted: {}", error.without_url()),
    }
}

fn is_slack(location: &Url) -> bool {
    is_slack_host(location.host_str().unwrap_or_default()) && location.scheme() == "https"
}

fn is_slack_host(host: &str) -> bool {
    host == SLACK_HOST || host.strip_suffix(SLACK_HOST).is_some_and(|rest| rest.ends_with('.'))
}

fn is_sign_in_page(requested: &Url, response: &reqwest::Response) -> bool {
    let holds = |name, text: &str| {
        let value = response.headers().get(name).and_then(|value| value.to_str().ok());
        value.is_some_and(|value| value.to_lowercase().contains(text))
    };
    let direct = response.url() == requested && requested.path().contains(FILE_PATH);

    holds(header::CONTENT_TYPE, "text/html") && !holds(header::CONTENT_DISPOSITION, "attachment") && !direct
}

#[cfg(test)]
mod tests {
    use super::{is_slack_host, quiet};

    #[test]
    fn a_bot_never_notifies_a_whole_channel_or_group() {
        for mention in
            ["<!channel>", "<!here>", "<!everyone>", "<!HERE|here>", "<!subteam^S1>", "<!subteam^S1|@team>"]
        {
            let text = quiet(&format!("Done {mention}, <<!here>"));
            assert_eq!(text, format!("Done <\u{2060}{}, <<\u{2060}!here>", &mention[1..]));
        }

        let kept = "<@U1> see <#C1>, <https://example.org|here> and <!date^1^{date}|then>";
        assert_eq!(quiet(kept), kept);
    }

    #[test]
    fn only_slack_hosts_count_as_slack() {
        assert!(["slack.com", "wss-primary.slack.com"].into_iter().all(is_slack_host));
        assert!(!["example.org", "notslack.com", "slack.com.example.org", ""].into_iter().any(is_slack_host));
    }
}
