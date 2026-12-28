use chrono::Utc;
use slack_morphism::SlackSigningSecret;
use slack_morphism::signature_verifier::SlackEventSignatureVerifier;
use tanuki_plugin::protocol::PluginEvent;

use crate::desk::Desk;
use crate::errors::{Result, SlackError};
use crate::events::{
    Event, SlackAppUninstalled, SlackChannelRestricted, SlackMessageReceived, SlackReactionChanged,
    SlackUninstallReason, actor, mentioned_users, message_key, moment,
};
use crate::files::read_attachments;
use crate::models::App;
use crate::queries;
use crate::wire::{Callback, Envelope};

const CONVERSATION_SUBTYPES: [&str; 2] = ["thread_broadcast", "file_share"];
const RESTRICTED: &str = "channel_convert_to_private";
const CHALLENGE_LIMIT: usize = 4 * 1024;
const SIGNATURE_SECONDS: u64 = 5 * 60;

pub struct Signature<'a> {
    body: &'a str,
    timestamp: &'a str,
    hash: &'a str,
}

impl<'a> Signature<'a> {
    pub fn read(headers: &'a [(String, String)], body: &'a str) -> Result<Self, SlackError> {
        let header = |name: &str| {
            let found = headers.iter().find(|(known, _)| known.eq_ignore_ascii_case(name));
            found.map(|(_, value)| &**value).filter(|value| !value.is_empty())
        };
        let timestamp =
            header(SlackEventSignatureVerifier::SLACK_SIGNED_TIMESTAMP).ok_or(SlackError::Signature)?;
        let hash =
            header(SlackEventSignatureVerifier::SLACK_SIGNED_HASH_HEADER).ok_or(SlackError::Signature)?;
        let signed_at: i64 = timestamp.parse().map_err(|_| SlackError::Signature)?;

        if Utc::now().timestamp().abs_diff(signed_at) > SIGNATURE_SECONDS {
            return Err(SlackError::Signature);
        }

        Ok(Self { body, timestamp, hash })
    }

    fn made_with(&self, secret: String) -> bool {
        let verifier = SlackEventSignatureVerifier::new(&SlackSigningSecret(secret));
        verifier.verify(self.hash, self.body, self.timestamp).is_ok()
    }
}

pub struct Intake<'a> {
    pub desk: &'a Desk,
}

impl Intake<'_> {
    pub async fn verify(&self, signature: Signature<'_>) -> Result<Envelope> {
        let envelope = serde_json::from_str(signature.body).map_err(|_| SlackError::Event)?;

        let trusted = match &envelope {
            Envelope::UrlVerification { .. } => self.expects_challenge(&signature).await?,
            Envelope::EventCallback(callback) => {
                self.sent_by(&callback.api_app_id, &callback.team_id, &signature).await?
            }
            Envelope::AppRateLimited { api_app_id, team_id } => {
                self.sent_by(api_app_id, team_id, &signature).await?
            }
        };

        if trusted { Ok(envelope) } else { Err(SlackError::Signature.into()) }
    }

    pub async fn read(&self, callback: Callback) -> Result<Option<PluginEvent>> {
        let Some(app) = queries::find_app_by_app_id(&self.desk.db, &callback.api_app_id).await? else {
            return Ok(None);
        };

        match &*callback.event.kind {
            "message" if callback.event.subtype.as_deref() == Some(RESTRICTED) => restricted(callback),
            "message" => self.read_message(&app, callback).await,
            "reaction_added" => self.read_reaction(callback, true).await,
            "reaction_removed" => self.read_reaction(callback, false).await,
            "app_uninstalled" => uninstalled(&app, callback, SlackUninstallReason::AppUninstalled),
            "tokens_revoked" if revokes_bot(&app, &callback) => {
                uninstalled(&app, callback, SlackUninstallReason::TokensRevoked)
            }
            _ => Ok(None),
        }
    }

    async fn expects_challenge(&self, signature: &Signature<'_>) -> Result<bool> {
        if signature.body.len() > CHALLENGE_LIMIT {
            return Ok(false);
        }

        if queries::exists_app_awaiting_secret(&self.desk.db).await? {
            return Ok(true);
        }

        let secrets = queries::list_signing_secrets(&self.desk.db).await?;

        for sealed in &secrets {
            if self.signed(signature, sealed).await? {
                return Ok(true);
            }
        }

        Ok(false)
    }

    async fn sent_by(&self, app_id: &str, team_id: &str, signature: &Signature<'_>) -> Result<bool> {
        let app = queries::find_app_by_app_id(&self.desk.db, app_id).await?;
        let sealed = app.filter(|app| app.team_id == team_id).and_then(|app| app.signing_secret_sealed);

        match sealed {
            Some(sealed) => self.signed(signature, &sealed).await,
            None => Ok(false),
        }
    }

    async fn signed(&self, signature: &Signature<'_>, sealed: &str) -> Result<bool> {
        let secret = self.desk.try_open(sealed).await?.filter(|secret| !secret.trim().is_empty());
        Ok(secret.is_some_and(|secret| signature.made_with(secret)))
    }

    async fn read_message(&self, receiver: &App, callback: Callback) -> Result<Option<PluginEvent>> {
        let Callback { team_id, event: body, .. } = callback;
        let (Some(ts), Some(channel_id), Some(receiver)) = (body.ts, body.channel, &receiver.bot_user_id)
        else {
            return Ok(None);
        };

        if body.subtype.is_some_and(|subtype| !CONVERSATION_SUBTYPES.contains(&&*subtype)) {
            return Ok(None);
        }

        let author = match &body.user {
            Some(user_id) => queries::find_app_by_bot_user(&self.desk.db, &team_id, user_id).await?,
            None => None,
        };
        let key = message_key(SlackMessageReceived::NAME, &team_id, &channel_id, &ts);
        let mut message = SlackMessageReceived {
            author_is_bot: body.bot_id.is_some() || author.is_some(),
            posted_by_bot_id: author.as_ref().map(|author| author.bot_id),
            direct_to_user_id: None,
            mentioned_user_ids: mentioned_users(&body.text),
            is_thread_reply: body.thread_ts.as_ref().is_some_and(|root| *root != ts),
            files: read_attachments(&ts, body.files),
            team_id,
            channel_id,
            channel_type: body.channel_type,
            ts,
            thread_ts: body.thread_ts,
            user_id: body.user,
            text: body.text,
        };
        message.direct_to_user_id = message.is_direct().then(|| receiver.clone());

        Ok(Some(PluginEvent {
            key: Some(key),
            conversation: Some(message.conversation()),
            ..message.event()?
        }))
    }

    async fn read_reaction(&self, callback: Callback, added: bool) -> Result<Option<PluginEvent>> {
        let Callback { api_app_id, team_id, event_id, event: body } = callback;
        let (Some(item), Some(user_id), Some(emoji), Some(moment)) =
            (body.item, body.user, body.reaction, body.event_ts.as_deref().and_then(moment))
        else {
            return Ok(None);
        };
        let ("message", Some(channel_id), Some(ts)) = (&*item.kind, &item.channel, &item.ts) else {
            return Ok(None);
        };

        let reply = queries::find_reply_target(&self.desk.db, &api_app_id, channel_id, ts, &user_id).await?;

        let Some(reply) = reply else {
            return Ok(None);
        };

        let changed = SlackReactionChanged {
            bot_id: reply.bot_id,
            request_id: reply.request_id,
            actor_id: actor(&team_id, &user_id),
            emoji,
            added,
        };
        let key = Some(format!("{}:{team_id}:{event_id}", SlackReactionChanged::NAME));
        Ok(Some(PluginEvent { key, occurred_at: Some(moment), ..changed.event()? }))
    }
}

fn revokes_bot(app: &App, callback: &Callback) -> bool {
    let revoked = callback.event.tokens.as_ref();
    revoked.zip(app.bot_user_id.as_ref()).is_some_and(|(tokens, user_id)| tokens.bot.contains(user_id))
}

fn restricted(callback: Callback) -> Result<Option<PluginEvent>> {
    let Callback { team_id, event, .. } = callback;
    let (Some(channel_id), Some(ts)) = (event.channel, event.ts) else {
        return Ok(None);
    };

    let key = Some(message_key(SlackChannelRestricted::NAME, &team_id, &channel_id, &ts));
    let restricted = SlackChannelRestricted { team_id, channel_id };
    Ok(Some(PluginEvent { key, ..restricted.event()? }))
}

fn uninstalled(app: &App, callback: Callback, reason: SlackUninstallReason) -> Result<Option<PluginEvent>> {
    let Callback { api_app_id, team_id, event_id, .. } = callback;
    let key = Some(format!("{}:{team_id}:{event_id}", SlackAppUninstalled::NAME));
    let uninstalled = SlackAppUninstalled { bot_id: app.bot_id, team_id, app_id: api_app_id, reason };
    Ok(Some(PluginEvent { key, ..uninstalled.event()? }))
}

#[cfg(test)]
mod tests {
    use hmac::{Hmac, KeyInit, Mac};
    use sha2::Sha256;

    use super::*;

    const SECRET: &str = "signing secret";
    const HOUR: i64 = 60 * 60;

    fn sign(body: &str, age: i64) -> Vec<(String, String)> {
        let timestamp = (Utc::now().timestamp() - age).to_string();
        let signed = Hmac::<Sha256>::new_from_slice(SECRET.as_bytes())
            .unwrap()
            .chain_update(format!("v0:{timestamp}:{body}"));
        let hash = format!("v0={}", hex::encode(signed.finalize().into_bytes()));

        vec![("X-Slack-Request-Timestamp".to_owned(), timestamp), ("X-Slack-Signature".to_owned(), hash)]
    }

    #[test]
    fn an_event_needs_a_recent_signature() {
        let recent = sign("{}", 0);
        let signature = Signature::read(&recent, "{}").unwrap();
        let altered = Signature::read(&recent, "{ }").unwrap();

        assert!(signature.made_with(SECRET.to_owned()));
        assert!(!signature.made_with("another secret".to_owned()));
        assert!(!altered.made_with(SECRET.to_owned()));
        assert!(Signature::read(&[], "{}").is_err());
        assert!(Signature::read(&sign("{}", HOUR), "{}").is_err());
        assert!(Signature::read(&sign("{}", -HOUR), "{}").is_err());
    }
}
