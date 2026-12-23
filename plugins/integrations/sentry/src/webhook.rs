use std::collections::HashMap;

use chrono::{DateTime, SecondsFormat, Utc};
use hmac::{Hmac, KeyInit, Mac};
use secrecy::ExposeSecret;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use sha2::Sha256;
use tanuki::prelude::*;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::parse;
use url::Url;

use crate::errors::SentryError;
use crate::events::IssueRegressed;
use crate::queries;
use crate::schema::{EventId, IssueId, SentryBotSettings, SentryConnectionSettings, SentryWebhook, Slug};

#[derive(Deserialize)]
struct Envelope {
    action: String,
    installation: Installation,
}

#[derive(Deserialize)]
struct Installation {
    uuid: Uuid,
}

#[derive(Deserialize)]
struct Delivery<T> {
    data: T,
}

#[derive(Deserialize)]
struct IssueChange {
    issue: ChangedIssue,
}

#[derive(Deserialize)]
struct ChangedIssue {
    id: IssueId,
    project: Project,
    status: String,
    substatus: Option<String>,
    #[serde(rename = "lastSeen")]
    last_seen: DateTime<Utc>,
    environment: Option<String>,
}

#[derive(Deserialize)]
struct Project {
    slug: Slug,
}

#[derive(Deserialize)]
struct Alert {
    event: AlertEvent,
    triggered_rule: Option<String>,
}

#[derive(Deserialize)]
struct AlertEvent {
    issue_id: IssueId,
    event_id: EventId,
    url: Url,
    environment: Option<String>,
    #[serde(default)]
    tags: Vec<(String, String)>,
}

struct Regression {
    project: Slug,
    issue_id: IssueId,
    transition_id: String,
    environment: Option<String>,
}

impl ChangedIssue {
    fn regression(self) -> Option<Regression> {
        if self.status != "unresolved" || self.substatus.as_deref() != Some("regressed") {
            return None;
        }

        let precision = match self.last_seen.timestamp_subsec_micros() {
            0 => SecondsFormat::Secs,
            _ => SecondsFormat::Micros,
        };

        Some(Regression {
            project: self.project.slug,
            issue_id: self.id,
            transition_id: self.last_seen.to_rfc3339_opts(precision, false),
            environment: self.environment,
        })
    }
}

impl AlertEvent {
    fn regression(self, organization: &str) -> Option<Regression> {
        let path = self.url.path().strip_prefix(&format!("/api/0/projects/{organization}/"))?;
        let path = path.strip_suffix('/').unwrap_or(path);
        let project = path.strip_suffix(&format!("/events/{}", self.event_id))?.parse().ok()?;
        let tagged = self.tags.into_iter().collect::<HashMap<_, _>>().remove("environment");

        Some(Regression {
            project,
            issue_id: self.issue_id,
            transition_id: self.event_id.into(),
            environment: self.environment.filter(|environment| !environment.is_empty()).or(tagged),
        })
    }
}

impl SentryWebhook {
    pub async fn receive(
        &self,
        db: &Db,
        body: &[u8],
        signature: &str,
        resource: &str,
    ) -> Result<Vec<Occurrence>> {
        self.verify(body, signature)?;

        let Some(regression) = self.regression(body, resource)? else {
            return Ok(Vec::new());
        };
        let mut events = Vec::new();

        for assignment in queries::list_assignments(db, &self.organization).await? {
            let connection =
                parse::<SentryConnectionSettings>(assignment.connection_settings.0.clone().into());

            if !connection.is_ok_and(|settings| self.serves(&settings)) {
                continue;
            }

            let settings: SentryBotSettings = parse(assignment.settings.0.clone().into())?;

            if settings.allows(&regression.project) {
                events.push(self.announce(&regression, assignment.version()));
            }
        }

        Ok(events)
    }

    fn verify(&self, body: &[u8], signature: &str) -> Result<(), SentryError> {
        let secret = self.client_secret.expose_secret().as_bytes();
        let signature = hex::decode(signature).map_err(|_| SentryError::InvalidWebhook)?;

        Hmac::<Sha256>::new_from_slice(secret)
            .expect("HMAC takes a key of any length")
            .chain_update(body)
            .verify_slice(&signature)
            .map_err(|_| SentryError::InvalidWebhook)
    }

    fn regression(&self, body: &[u8], resource: &str) -> Result<Option<Regression>, SentryError> {
        let envelope: Envelope = read(body)?;

        if envelope.installation.uuid != self.installation_id {
            return Err(SentryError::InvalidWebhook);
        }

        match (&self.regression_rule, resource, envelope.action.as_str()) {
            (None, "issue", "unresolved") => {
                let change: Delivery<IssueChange> = read(body)?;
                Ok(change.data.issue.regression())
            }
            (Some(rule), "event_alert", "triggered") => {
                let alert: Delivery<Alert> = read(body)?;

                if alert.data.triggered_rule.as_deref() != Some(rule) {
                    return Ok(None);
                }

                let regression = alert.data.event.regression(&self.organization);
                regression.ok_or(SentryError::InvalidWebhook).map(Some)
            }
            _ => Ok(None),
        }
    }

    fn announce(&self, regression: &Regression, binding: BotConnectionVersion) -> Occurrence {
        let Regression { project, issue_id, transition_id, environment } = regression;
        let bot_id = binding.bot_id;
        let installation = self.installation_id;
        let regressed = IssueRegressed {
            bot_id,
            binding,
            message: format!("Sentry issue {issue_id} regressed in {project}."),
            organization: self.organization.to_string(),
            project: project.to_string(),
            environment: environment.clone(),
            issue_id: issue_id.to_string(),
            transition_id: transition_id.clone(),
        };

        regressed
            .keyed(format!("sentry.issue.regressed:{bot_id}:{installation}:{issue_id}:{transition_id}"))
            .into_occurrence()
    }
}

fn read<T: DeserializeOwned>(body: &[u8]) -> Result<T, SentryError> {
    serde_json::from_slice(body).map_err(|_| SentryError::InvalidWebhook)
}
