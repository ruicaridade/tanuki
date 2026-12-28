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
mod text;
mod web;
mod wire;

use std::sync::Arc;

use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    ChannelRequest, ComposeRequest, ComposedTurn, ConnectionCheck, EventQuestion, HookCall, InitiatorAnswer,
    PluginConversation, PluginEvent, PluginOpenedChannel, PostRequest, ReplyAnswer, ReplyRequest,
    SubscriptionCheck, WebAnswer, WebRequest,
};
use tanuki_plugin::{Core, Plugin, Refusal, Result, async_trait, database, parse, render};

use crate::accounts::Accounts;
use crate::api::TelegramApi;
use crate::connection::TelegramCredential;
use crate::connector::{Connector, listens_to_itself};
use crate::errors::TelegramError;
use crate::events::{
    AboutBot, AboutConnection, Place, Spoken, TURN_OUTCOMES, TelegramMessageReceived,
    TelegramMessageRequested, TelegramStrangerWrote, TelegramTypingExpired, TurnRequested, read,
};
use crate::intake::Intake;
use crate::messenger::Messenger;

const NAME: &str = "telegram";
const ADDRESS: &str = "https://api.telegram.org";
const TYPING_REFRESHES: u32 = 72;
const CONTEXT: &str = include_str!("../prompts/context.md.j2");
const MESSAGE: &str = include_str!("../prompts/message.md.j2");

pub struct Telegram {
    api: Arc<TelegramApi>,
    db: PgPool,
}

impl Telegram {
    pub fn new() -> Result<Self> {
        Self::at(ADDRESS)
    }

    pub fn at(address: impl Into<String>) -> Result<Self> {
        let api = TelegramApi::new(address).map_err(Refusal::permanent)?;
        Ok(Self { api: Arc::new(api), db: database()? })
    }

    fn messenger(&self, core: Core) -> Messenger {
        Messenger { api: self.api.clone(), core }
    }

    fn accounts(&self, core: Core) -> Accounts {
        Accounts { db: self.db.clone(), core }
    }

    async fn run(&self, call: HookCall) -> errors::Result<Vec<PluginEvent>> {
        let HookCall { hook, event, operation_id, final_attempt, core, .. } = call;
        let core = Core::from(core);
        let messenger = self.messenger(core.clone());
        let accounts = self.accounts(core.clone());
        let connector = Connector { db: self.db.clone(), api: self.api.clone(), core, operation_id };

        match hook.as_str() {
            "refresh_webhooks" => return connector.request_all().await,
            "renew_webhooks" => {
                return connector.request_sharing(read::<AboutConnection>(&event)?.connection_id).await;
            }
            "request_webhook" => {
                connector.replace(read::<AboutBot>(&event)?.bot_id, event.occurred_at).await?
            }
            "forget_connection" | "forget_bot" => {
                connector.forget(read::<AboutBot>(&event)?.bot_id, event.occurred_at).await?
            }
            "connect_webhook" => connector.connect(read::<AboutBot>(&event)?.bot_id, final_attempt).await?,
            "link_account" => accounts.link(read(&event)?, operation_id).await?,
            "answer_stranger" => {
                let TelegramStrangerWrote { place, reply_to } = read(&event)?;
                return Ok(vec![messenger.post(place, reply_to, &messenger.explain_linking()).await?]);
            }
            "post_requested" => {
                let TelegramMessageRequested { place, text } = read(&event)?;
                return Ok(vec![messenger.post(place, None, &text).await?]);
            }
            "show_typing" => {
                let origin_id = read::<TurnRequested>(&event)?.origin_event_id;
                let origin = messenger.core.get_event(origin_id).await?;
                let origin = origin.as_ref().map(TelegramMessageReceived::find).transpose()?.flatten();
                let origin = origin.ok_or(TelegramError::ReplyOrigin(origin_id))?;
                let typing = TelegramTypingExpired {
                    place: origin.place(),
                    message_id: origin.message_id,
                    request_id: event.id,
                    refreshes: 0,
                };

                return Ok(messenger.show_typing(typing, origin.direct).await?.into_iter().collect());
            }
            "keep_typing" => {
                let typing: TelegramTypingExpired = read(&event)?;
                let ended = messenger.core.caused(typing.request_id, &TURN_OUTCOMES).await?;

                if !ended.is_empty() || typing.refreshes >= TYPING_REFRESHES {
                    return Ok(Vec::new());
                }

                let refreshed = TelegramTypingExpired { refreshes: typing.refreshes + 1, ..typing };
                return Ok(messenger.show_typing(refreshed, true).await?.into_iter().collect());
            }
            name => return Err(Refusal::refused(format!("no hook is named {name:?}")).into()),
        }

        Ok(Vec::new())
    }

    async fn take_in(&self, request: WebRequest) -> errors::Result<WebAnswer> {
        let intake = Intake { db: self.db.clone(), core: request.core.clone().into() };
        let event = intake.read(&request).await?;
        Ok(WebAnswer { events: event.into_iter().collect(), ..web::empty(StatusCode::OK) })
    }

    async fn compose_turn(&self, request: ComposeRequest) -> errors::Result<ComposedTurn> {
        let message = TelegramMessageReceived::find(&request.event)?.ok_or(TelegramError::Event)?;
        let connected = queries::find_bot(&self.db, request.bot.id).await?;
        let connected = connected.ok_or(TelegramError::Disconnected)?;
        let context = json!({
            "username": connected.username,
            "direct": message.direct,
        });

        Ok(ComposedTurn {
            context: render(CONTEXT, context)?,
            text: render(MESSAGE, &message)?,
            steerable: true,
            addressed: message.direct || message.addressed,
        })
    }

    async fn find_initiator(&self, question: EventQuestion) -> errors::Result<InitiatorAnswer> {
        let Some(message) = TelegramMessageReceived::find(&question.event)? else {
            return Ok(InitiatorAnswer::default());
        };

        let user_id = queries::find_account_owner(&self.db, message.sender_id).await?;
        Ok(InitiatorAnswer { known: user_id.is_some(), user_id, identity: None })
    }

    async fn open(&self, request: ChannelRequest) -> errors::Result<Option<PluginOpenedChannel>> {
        let bot_id = request.bot.id;
        let Some(place) = request.target.and_then(|target| Place::read(bot_id, &target)) else {
            return Ok(None);
        };

        if queries::find_bot(&self.db, bot_id).await?.is_none() {
            return Ok(None);
        }

        let arguments = json!({ "chat_id": place.chat_id.to_string(), "topic_id": place.topic_id });
        let requirements = json!({ "constraints": [], "enforced": {} });

        Ok(Some(PluginOpenedChannel {
            target: place.target(),
            arguments: serde_json::from_value(arguments)?,
            requirements: serde_json::from_value(requirements)?,
        }))
    }

    async fn write(&self, request: PostRequest) -> errors::Result<PluginEvent> {
        let message: Spoken = read(&request.message)?;
        let place = Place::read(message.bot_id, &request.target).ok_or(TelegramError::Event)?;
        self.messenger(request.core.into()).post(place, None, &message.text).await
    }
}

#[async_trait]
impl Plugin for Telegram {
    async fn check(&self, connection: ConnectionCheck) -> Result {
        let credential: TelegramCredential = parse(Value::Object(connection.credential))?;
        self.api.get_me(&credential.bot_token).await?;
        Ok(())
    }

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        Ok(self.run(call).await?)
    }

    async fn receive(&self, request: WebRequest) -> Result<WebAnswer> {
        Ok(web::answer(self.take_in(request).await)?)
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        let accounts = self.accounts(request.core.clone().into());
        Ok(web::answer(routes::serve(&accounts, request).await)?)
    }

    async fn compose(&self, request: ComposeRequest) -> Result<Option<ComposedTurn>> {
        Ok(Some(self.compose_turn(request).await?))
    }

    async fn initiator(&self, question: EventQuestion) -> Result<InitiatorAnswer> {
        Ok(self.find_initiator(question).await?)
    }

    async fn conversation(&self, question: EventQuestion) -> Result<Option<PluginConversation>> {
        let message = TelegramMessageReceived::find(&question.event)?;
        Ok(message.map(|message| message.conversation()))
    }

    async fn refuses(&self, check: SubscriptionCheck) -> Result<Option<String>> {
        let bot_id = check.bot.id;
        let refused = !listens_to_itself(bot_id, &Value::Object(check.subscription));
        Ok(refused.then(|| format!("filter on bot_id, equal to {bot_id}, which is you")))
    }

    async fn reply(&self, request: ReplyRequest) -> Result<ReplyAnswer> {
        Ok(self.messenger(request.core.clone().into()).reply(&request).await?)
    }

    async fn open_channel(&self, request: ChannelRequest) -> Result<Option<PluginOpenedChannel>> {
        Ok(self.open(request).await?)
    }

    async fn post(&self, request: PostRequest) -> Result<Vec<PluginEvent>> {
        Ok(vec![self.write(request).await?])
    }
}
