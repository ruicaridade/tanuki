use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use aws_config::SdkConfig;
use aws_config::timeout::TimeoutConfig;
use aws_sdk_bedrockagentcore::Client;
use aws_sdk_bedrockagentcore::config::ProvideCredentials;
use aws_sdk_bedrockagentcore::types::{BrowserSessionStatus, BrowserSessionStream};
use aws_sigv4::http_request::{SignableBody, SignableRequest, SigningSettings, sign};
use aws_sigv4::sign::v4::SigningParams;

use crate::errors::BrowserError;
use crate::settings::BrowserSettings;

const SERVICE: &str = "bedrock-agentcore";
const SECONDS_PER_MINUTE: i32 = 60;

pub struct RemoteBrowser {
    pub settings: BrowserSettings,
    client: Client,
    aws: SdkConfig,
}

pub struct Session {
    pub id: String,
    pub endpoint: String,
}

impl RemoteBrowser {
    pub async fn connect(settings: BrowserSettings, read_timeout: Duration) -> Self {
        let timeouts = TimeoutConfig::builder().read_timeout(read_timeout).build();
        let aws = aws_config::from_env().timeout_config(timeouts).load().await;

        Self { settings, client: Client::new(&aws), aws }
    }

    pub fn facts(&self) -> [String; 3] {
        let minutes = self.settings.timeout / SECONDS_PER_MINUTE;

        [
            "Your browser runs in the cloud, one per conversation, and keeps its pages between turns."
                .to_owned(),
            format!("It ends at most {minutes} minutes after it starts."),
            "Act on elements by the refs in the latest snapshot; refs change when the page does.".to_owned(),
        ]
    }

    pub async fn session(&self, id: Option<&str>) -> Result<Session, BrowserError> {
        if let Some(id) = id
            && let Some(session) = self.find(id).await?
        {
            return Ok(session);
        }

        let started = self
            .client
            .start_browser_session()
            .browser_identifier(&self.settings.identifier)
            .session_timeout_seconds(self.settings.timeout)
            .send()
            .await
            .map_err(BrowserError::unavailable)?;

        Session::new(started.session_id, started.streams)
    }

    async fn find(&self, id: &str) -> Result<Option<Session>, BrowserError> {
        let request =
            self.client.get_browser_session().browser_identifier(&self.settings.identifier).session_id(id);

        match request.send().await {
            Ok(found) if found.status == Some(BrowserSessionStatus::Ready) => {
                Session::new(found.session_id, found.streams).map(Some)
            }
            Ok(_) => Ok(None),
            Err(error) => match error.into_service_error() {
                error if error.is_resource_not_found_exception() => Ok(None),
                error => Err(BrowserError::unavailable(error)),
            },
        }
    }

    pub async fn sign(&self, endpoint: &str) -> Result<HashMap<String, String>, BrowserError> {
        let provider = self.aws.credentials_provider().ok_or(BrowserError::NoCredentials)?;
        let credentials = provider.provide_credentials().await.map_err(|_| BrowserError::NoCredentials)?;
        let identity = credentials.into();
        let signing = SigningParams::builder()
            .identity(&identity)
            .region(self.aws.region().map_or("", |region| region.as_ref()))
            .name(SERVICE)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .map_err(BrowserError::unsigned)?;

        let address = endpoint.replacen("wss://", "https://", 1);
        let request = SignableRequest::new("GET", address, std::iter::empty(), SignableBody::Bytes(&[]))
            .map_err(BrowserError::unsigned)?;
        let (instructions, _) = sign(request, &signing.into()).map_err(BrowserError::unsigned)?.into_parts();

        Ok(instructions.headers().map(|(name, value)| (name.to_owned(), value.to_owned())).collect())
    }
}

impl Session {
    fn new(id: String, streams: Option<BrowserSessionStream>) -> Result<Self, BrowserError> {
        let automation = streams.and_then(|streams| streams.automation_stream);
        let reason = || "the session has no automation stream".to_owned();
        let automation = automation.ok_or_else(|| BrowserError::Unavailable { reason: reason() })?;

        Ok(Self { id, endpoint: automation.stream_endpoint })
    }
}
