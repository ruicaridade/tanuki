mod accounts;
mod api;
mod connection;
mod connector;
mod errors;
mod events;
mod intake;
mod messenger;
mod models;
mod queries;
mod routes;
mod schema;
mod signature;
mod web;
mod wire;

use std::sync::Arc;

use serde_json::json;
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    ChannelRequest, ComposeRequest, ComposedTurn, ConnectionCheck, CoreAccess, EventQuestion, HookCall,
    InitiatorAnswer, PluginConversation, PluginEvent, PluginOpenedChannel, PostRequest, ReplyAnswer,
    ReplyRequest, ReplyStep, SubscriptionCheck, WebAnswer, WebRequest,
};
use tanuki_plugin::{Core, Plugin, Refusal, Result, async_trait, database, render};

use crate::accounts::Accounts;
use crate::api::PhotonApi;
use crate::connection::Project;
use crate::connector::{Connector, listens_to_itself};
use crate::errors::MessageError;
use crate::events::{
    BotAssigned, BotGone, ConnectionChanged, Event, ImessageLinkRequested, ImessageReceived,
    ImessageRequested, ImessageStrangerWrote, ImessageTypingExpired, ImessageWebhookRequested, Place,
    TurnRequested, read,
};
use crate::intake::Intake;
use crate::messenger::Messenger;

const NAME: &str = "imessage";
const CONTEXT: &str = include_str!("../prompts/context.md.j2");
const MESSAGE: &str = include_str!("../prompts/message.md.j2");

pub struct Imessage {
    api: Arc<PhotonApi>,
    db: PgPool,
}

impl Imessage {
    pub fn new() -> Result<Self> {
        Ok(Self { api: Arc::default(), db: database()? })
    }

    fn connector(&self, core: CoreAccess) -> Connector {
        Connector { db: self.db.clone(), api: self.api.clone(), core: Core::from(core) }
    }

    fn messenger(&self, core: CoreAccess) -> Messenger {
        Messenger { connector: self.connector(core) }
    }

    fn accounts(&self, core: CoreAccess) -> Accounts {
        Accounts { connector: self.connector(core) }
    }
}

#[async_trait]
impl Plugin for Imessage {
    async fn check(&self, connection: ConnectionCheck) -> Result {
        let project = Project::read(connection.credential, connection.settings)?;

        self.api.find_line(&project, "").await?;
        self.api.list_destinations(&project).await?;
        Ok(())
    }

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        let HookCall { hook, event, operation_id, final_attempt, core, .. } = call;
        let connector = || self.connector(core.clone());
        let messenger = || self.messenger(core.clone());

        let events = match hook.as_str() {
            "refresh_webhooks" => connector().request_all().await?,
            "request_webhook" => {
                let assigned: BotAssigned = read(&event)?;
                connector().request(assigned.bot_id, assigned.previous_connection_id).await?
            }
            "renew_webhooks" => {
                let updated: ConnectionChanged = read(&event)?;
                connector().request_sharing(updated.connection_id).await?
            }
            "forget_connection" | "forget_bot" => {
                let gone: BotGone = read(&event)?;
                connector().forget(gone.bot_id, operation_id, event.occurred_at).await?;
                Vec::new()
            }
            "connect_webhook" => {
                let request: ImessageWebhookRequested = read(&event)?;
                connector().connect(request.bot_id, operation_id, final_attempt).await?
            }
            "link_account" => {
                let request: ImessageLinkRequested = read(&event)?;
                self.accounts(core).link(&request, operation_id).await?
            }
            "answer_stranger" => {
                let stranger: ImessageStrangerWrote = read(&event)?;
                vec![messenger().explain_linking(stranger.place).await?]
            }
            "post_requested" => {
                let request: ImessageRequested = read(&event)?;
                vec![messenger().post(request.place, &request.text).await?]
            }
            "show_typing" => {
                let turn: TurnRequested = read(&event)?;
                messenger().start_typing(event.id, turn.origin_event_id).await?
            }
            "keep_typing" => {
                let typing: ImessageTypingExpired = read(&event)?;
                messenger().keep_typing(typing).await?
            }
            name => return Err(Refusal::refused(format!("no hook is named {name:?}"))),
        };
        Ok(events)
    }

    async fn receive(&self, request: WebRequest) -> Result<WebAnswer> {
        let intake = Intake { db: self.db.clone(), core: Core::from(request.core.clone()) };
        Ok(web::answered(intake.receive(&request).await))
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        let accounts = self.accounts(request.core.clone());
        Ok(web::answered(routes::answer(&accounts, &request).await))
    }

    async fn compose(&self, request: ComposeRequest) -> Result<Option<ComposedTurn>> {
        let message = ImessageReceived::of(&request.event).ok_or(MessageError::Event)?;

        Ok(Some(ComposedTurn {
            context: render(CONTEXT, json!({}))?,
            text: render(MESSAGE, &message)?,
            steerable: true,
            addressed: true,
        }))
    }

    async fn initiator(&self, question: EventQuestion) -> Result<InitiatorAnswer> {
        let Some(message) = ImessageReceived::of(&question.event) else {
            return Ok(InitiatorAnswer::default());
        };

        let owner = queries::find_account_owner(&self.db, &message.handle).await.map_err(Refusal::new)?;
        Ok(InitiatorAnswer { known: owner.is_some(), user_id: owner, identity: None })
    }

    async fn conversation(&self, question: EventQuestion) -> Result<Option<PluginConversation>> {
        Ok(ImessageReceived::of(&question.event).map(|message| message.conversation()))
    }

    async fn refuses(&self, check: SubscriptionCheck) -> Result<Option<String>> {
        let bot_id = check.bot.id;
        let refused = !listens_to_itself(bot_id, &check.subscription);
        Ok(refused.then(|| format!("filter on bot_id, equal to {bot_id}, which is you")))
    }

    async fn reply(&self, request: ReplyRequest) -> Result<ReplyAnswer> {
        let origin = ImessageReceived::of(&request.origin);
        let place = origin.ok_or(MessageError::Origin(request.origin.id))?.place();
        let messenger = self.messenger(request.core);

        let posted = match request.step {
            ReplyStep::PostMessage | ReplyStep::PostNotice => {
                let message: events::Said = read(&request.event)?;
                Some(messenger.post(place, &message.text).await?)
            }
            ReplyStep::EndTurn => {
                messenger.stop_typing(&place).await?;
                None
            }
            ReplyStep::MarkHopLimit => Some(messenger.explain_hop_limit(place).await?),
            ReplyStep::RefuseAccess => messenger.refuse_access(place, read(&request.event)?).await?,
        };

        Ok(ReplyAnswer { told: posted.is_some(), events: posted.into_iter().collect() })
    }

    async fn open_channel(&self, request: ChannelRequest) -> Result<Option<PluginOpenedChannel>> {
        let bot_id = request.bot.id;
        let Some(place) = request.target.and_then(|target| Place::read(bot_id, &target)) else {
            return Ok(None);
        };

        if queries::find_bot(&self.db, bot_id).await.map_err(Refusal::new)?.is_none() {
            return Ok(None);
        }

        Ok(Some(PluginOpenedChannel {
            target: place.target(),
            arguments: events::object(json!({ "space_id": place.space_id, "line_id": place.line_id })),
            requirements: events::object(json!({})),
        }))
    }

    async fn post(&self, request: PostRequest) -> Result<Vec<PluginEvent>> {
        let message: events::MessageRequested = read(&request.message)?;
        let place = Place::read(message.bot_id, &request.target).ok_or(MessageError::Event)?;

        Ok(vec![self.messenger(request.core).post(place, &message.text).await?])
    }
}
