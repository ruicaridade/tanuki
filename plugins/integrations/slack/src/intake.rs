use axum::http::HeaderMap;
use chrono::Utc;
use slack_morphism::SlackSigningSecret;
use slack_morphism::signature_verifier::SlackEventSignatureVerifier;
use tanuki::event::Draft;
use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;

use crate::errors::SlackError;
use crate::events::{
    SlackAppUninstalled, SlackChannelRestricted, SlackMessagePosted, SlackMessageReceived,
    SlackReactionChanged, SlackUninstallReason, actor, mentioned_users, message_key, moment,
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
    pub fn read(headers: &'a HeaderMap, body: &'a str) -> Result<Self, SlackError> {
        let header = |name| headers.get(name)?.to_str().ok().filter(|value| !value.is_empty());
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

#[derive(Service)]
pub struct Intake {
    db: Db,
    context: Dep<Context>,
    seal: Dep<SecretSeal>,
    events: EventSink,
}

impl Intake {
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

    pub async fn read(&self, callback: Callback) -> Result<Option<Occurrence>> {
        let Some(app) = queries::find_app_by_app_id(&self.db, &callback.api_app_id).await? else {
            return Ok(None);
        };

        Ok(match &*callback.event.kind {
            "message" if callback.event.subtype.as_deref() == Some(RESTRICTED) => {
                restricted(callback).map(Emit::into_occurrence)
            }
            "message" => self.read_message(&app, callback).await?.map(Emit::into_occurrence),
            "reaction_added" => self.read_reaction(callback, true).await?.map(Emit::into_occurrence),
            "reaction_removed" => self.read_reaction(callback, false).await?.map(Emit::into_occurrence),
            "app_uninstalled" => {
                Some(uninstalled(&app, callback, SlackUninstallReason::AppUninstalled).into_occurrence())
            }
            "tokens_revoked" if revokes_bot(&app, &callback) => {
                Some(uninstalled(&app, callback, SlackUninstallReason::TokensRevoked).into_occurrence())
            }
            _ => None,
        })
    }

    async fn expects_challenge(&self, signature: &Signature<'_>) -> Result<bool> {
        if signature.body.len() > CHALLENGE_LIMIT {
            return Ok(false);
        }

        if queries::exists_app_awaiting_secret(&self.db).await? {
            return Ok(true);
        }

        let secrets = queries::list_signing_secrets(&self.db).await?;
        Ok(secrets.iter().any(|sealed| self.signed(signature, sealed)))
    }

    async fn sent_by(&self, app_id: &str, team_id: &str, signature: &Signature<'_>) -> Result<bool> {
        let app = queries::find_app_by_app_id(&self.db, app_id).await?;
        let sealed = app.filter(|app| app.team_id == team_id).and_then(|app| app.signing_secret_sealed);
        Ok(sealed.is_some_and(|sealed| self.signed(signature, &sealed)))
    }

    fn signed(&self, signature: &Signature<'_>, sealed: &str) -> bool {
        let secret = self.seal.open(sealed).ok().filter(|secret| !secret.trim().is_empty());
        secret.is_some_and(|secret| signature.made_with(secret))
    }

    async fn read_message(
        &self,
        receiver: &App,
        callback: Callback,
    ) -> Result<Option<Draft<SlackMessageReceived>>> {
        let Callback { team_id, event: body, .. } = callback;
        let (Some(ts), Some(channel_id), Some(receiver)) = (body.ts, body.channel, &receiver.bot_user_id)
        else {
            return Ok(None);
        };

        if body.subtype.is_some_and(|subtype| !CONVERSATION_SUBTYPES.contains(&&*subtype)) {
            return Ok(None);
        }

        let author = match &body.user {
            Some(user_id) => queries::find_app_by_bot_user(&self.db, &team_id, user_id).await?,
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

        if author.is_none() {
            return Ok(Some(message.keyed(key)));
        }

        self.link_echo(message.keyed(key)).await.map(Some)
    }

    async fn link_echo(&self, echo: Draft<SlackMessageReceived>) -> Result<Draft<SlackMessageReceived>> {
        let SlackMessageReceived { team_id, channel_id, ts, .. } = &echo.body;
        let key = message_key(SlackMessagePosted::NAME, team_id, channel_id, ts);

        let Some(posted) = self.events.log().find(&self.db, &key).await? else {
            return Ok(echo.hops(self.context.settings.hop_limit.saturating_sub(1)));
        };

        let mut echo = echo.caused_by(&posted.envelope).hops(posted.envelope.hops);
        echo.envelope.trace_parent = posted.envelope.trace_parent;
        Ok(echo)
    }

    async fn read_reaction(
        &self,
        callback: Callback,
        added: bool,
    ) -> Result<Option<Draft<SlackReactionChanged>>> {
        let Callback { api_app_id, team_id, event_id, event: body } = callback;
        let (Some(item), Some(user_id), Some(emoji), Some(moment)) =
            (body.item, body.user, body.reaction, body.event_ts.as_deref().and_then(moment))
        else {
            return Ok(None);
        };
        let ("message", Some(channel_id), Some(ts)) = (&*item.kind, &item.channel, &item.ts) else {
            return Ok(None);
        };

        let reply = queries::find_reply_target(&self.db, &api_app_id, channel_id, ts, &user_id).await?;

        Ok(reply.map(|reply| {
            SlackReactionChanged {
                bot_id: reply.bot_id,
                request_id: reply.request_id,
                actor_id: actor(&team_id, &user_id),
                emoji,
                added,
            }
            .keyed(format!("{}:{team_id}:{event_id}", SlackReactionChanged::NAME))
            .occurred_at(moment)
        }))
    }
}

fn revokes_bot(app: &App, callback: &Callback) -> bool {
    let revoked = callback.event.tokens.as_ref();
    revoked.zip(app.bot_user_id.as_ref()).is_some_and(|(tokens, user_id)| tokens.bot.contains(user_id))
}

fn restricted(callback: Callback) -> Option<Draft<SlackChannelRestricted>> {
    let Callback { team_id, event, .. } = callback;
    let (channel_id, ts) = (event.channel?, event.ts?);
    let key = message_key(SlackChannelRestricted::NAME, &team_id, &channel_id, &ts);

    Some(SlackChannelRestricted { team_id, channel_id }.keyed(key))
}

fn uninstalled(app: &App, callback: Callback, reason: SlackUninstallReason) -> Draft<SlackAppUninstalled> {
    let Callback { api_app_id, team_id, event_id, .. } = callback;
    let key = format!("{}:{team_id}:{event_id}", SlackAppUninstalled::NAME);

    SlackAppUninstalled { bot_id: app.bot_id, team_id, app_id: api_app_id, reason }.keyed(key)
}
