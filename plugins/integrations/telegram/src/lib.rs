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
mod wire;

use std::sync::LazyLock;

use axum::extract::{Query, Request};
use axum::response::IntoResponse;
use include_dir::{Dir, include_dir};
use serde_json::json;
use tanuki::hooks::HookError;
use tanuki::http::{OpenApiRouter, StatusCode, read_body};
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;
use tanuki::turn::ToolRequirements;

use crate::accounts::Accounts;
use crate::api::TelegramApi;
use crate::connection::TelegramCredential;
use crate::connector::{Connector, listens_to_itself};
use crate::errors::TelegramError;
use crate::intake::{Intake, Recipient};
use crate::messenger::Messenger;

pub use crate::events::*;

const NAME: &str = "telegram";
const ADDRESS: &str = "https://api.telegram.org";
const SECRET_HEADER: &str = "x-telegram-bot-api-secret-token";
const MESSAGE_CHARACTERS: usize = 32_000;
const BODY_LIMIT: usize = 512 * 1024;
const TYPING_REFRESHES: u32 = 72;

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin(
    "telegram",
    roles(Integration, EventSource, TurnSource, Observer, Channels, ReplyChannel, DashboardRoutes)
)]
pub struct Telegram {
    api: Arc<TelegramApi>,
}

impl Telegram {
    pub fn at(address: impl Into<String>) -> Result<Self> {
        Ok(Self { api: Arc::new(TelegramApi::new(address)?) })
    }
}

impl Load for Telegram {
    fn load() -> Result<Self> {
        Self::at(ADDRESS)
    }
}

#[async_trait]
impl Plugin for Telegram {
    fn permissions(&self) -> Vec<ToolPermission> {
        self.posting().permissions()
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        starting.supply(self.api.clone());
        Ok(())
    }
}

#[async_trait]
impl Integration for Telegram {
    type Credential = TelegramCredential;
    type Settings = NoSettings;
    type BotSettings = NoSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "A Telegram bot of its own, which people write to in private chats and groups".to_owned()
    }

    async fn check_connection(&self, credential: TelegramCredential, _: NoSettings) -> Result {
        self.api.get_me(&credential.bot_token).await?;
        Ok(())
    }

    async fn integrate(
        &self,
        _scope: &Scope,
        _context: &ToolContext,
        _connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        Ok(PluginTurn::default())
    }
}

#[async_trait]
impl EventSource for Telegram {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let (head, body) = request.into_parts();
        let recipient: Query<Recipient> =
            Query::try_from_uri(&head.uri).map_err(|_| TelegramError::Unverified)?;
        let secret = head.headers.get(SECRET_HEADER).ok_or(TelegramError::Unverified)?;
        let body = read_body(body, BODY_LIMIT).await?;

        let intake = scope.get::<Intake>().await?;
        let event = intake.read(recipient.bot, secret.as_bytes(), &body).await?;
        Ok(Ingress { response: StatusCode::OK.into_response(), events: event.into_iter().collect() })
    }
}

#[async_trait]
impl TurnSource for Telegram {
    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        let message = event.on::<TelegramMessageReceived>().ok_or(TelegramError::Event)?;
        let connected = queries::find_bot(scope.db(), bot.id).await?.ok_or(TelegramError::Disconnected)?;
        let context = json!({
            "username": connected.username,
            "direct": message.direct,
        });

        Ok(Some(TurnInput {
            addressed: message.direct || message.addressed,
            ..TurnInput::new(
                PROMPTS.render("context.md.j2", context)?,
                PROMPTS.render("message.md.j2", json!(&*message))?,
            )
        }))
    }

    async fn initiator(&self, scope: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let Some(message) = event.on::<TelegramMessageReceived>() else {
            return Ok(None);
        };

        let owner = queries::find_account_owner(scope.db(), message.sender_id).await?;
        Ok(owner.map(|user_id| TurnInitiator { user_id: Some(user_id), identity: None }))
    }
}

#[async_trait]
impl Observer for Telegram {
    async fn refuses(&self, _: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        let refused = !listens_to_itself(bot, &draft.filter);
        Ok(refused.then(|| format!("filter on bot_id, equal to {}, which is you", bot.id)))
    }
}

#[async_trait]
impl ReplyChannel for Telegram {
    type Origin = TelegramMessageReceived;

    fn reply_receipt(&self) -> Option<&'static Kind> {
        Some(TelegramMessagePosted::kind())
    }

    async fn replies(&self, scope: &Scope) -> Result<Dep<dyn Replies<TelegramMessageReceived>>> {
        scope.get().await
    }
}

impl ActionInfo for Telegram {
    fn target_hint(&self) -> &'static str {
        "Paste a chat's number, with /topic when the group has topics."
    }
}

#[async_trait]
impl Channels for Telegram {
    fn posting(&self) -> Posting {
        let permission = ToolPermission {
            external_write: false,
            ..ToolPermission::new(
                "send_telegram_message",
                "Write in a Telegram chat it's in, other than the one it's answering.",
            )
        };

        Posting {
            permission: permission.arguments(["chat_id", "topic_id", "text"]),
            max_characters: Some(MESSAGE_CHARACTERS),
            files: None,
        }
    }

    fn conversation_target(&self, event: &Occurrence) -> Option<String> {
        Some(event.on::<TelegramMessageReceived>()?.place().target())
    }

    async fn open_channel(
        &self,
        scope: &Scope,
        bot: &Bot,
        target: &str,
        _source: Option<&Occurrence>,
    ) -> Result<Option<OpenedChannel>> {
        let Some(place) = Place::read(bot.id, target) else {
            return Ok(None);
        };

        if queries::find_bot(scope.db(), bot.id).await?.is_none() {
            return Ok(None);
        }

        let arguments = json!({ "chat_id": place.chat_id.to_string(), "topic_id": place.topic_id });

        Ok(Some(OpenedChannel {
            target: place.target(),
            arguments: serde_json::from_value(arguments)?,
            requirements: ToolRequirements::default(),
        }))
    }

    async fn post(&self, scope: &Scope, message: &On<BotMessageRequested>, target: &str) -> Result {
        let place = Place::read(message.bot_id, target).ok_or(TelegramError::Event)?;
        scope.get::<Messenger>().await?.post(place, None, &message.text).await
    }
}

impl DashboardRoutes for Telegram {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/telegram", routes::router())
    }
}

#[hooks]
impl Telegram {
    #[hook]
    async fn refresh_webhooks(&self, _: On<TanukiStarted>, connector: Dep<Connector>) -> Result {
        connector.request_all().await
    }

    #[hook(when = |assigned| assigned.plugin == NAME)]
    async fn request_webhook(
        &self,
        assigned: On<BotConnectionAssigned>,
        connector: Dep<Connector>,
    ) -> Result {
        connector.forget(assigned.bot_id).await?;
        connector.request(assigned.bot_id).await
    }

    #[hook(when = |updated| updated.plugin == NAME && updated.credential_changed)]
    async fn renew_webhooks(&self, updated: On<ConnectionUpdated>, connector: Dep<Connector>) -> Result {
        connector.request_sharing(updated.connection_id).await
    }

    #[hook(when = |unassigned| unassigned.plugin == NAME)]
    async fn forget_connection(
        &self,
        unassigned: On<BotConnectionUnassigned>,
        connector: Dep<Connector>,
    ) -> Result {
        connector.forget(unassigned.bot_id).await
    }

    #[hook]
    async fn forget_bot(&self, bot: On<BotDeleted>, connector: Dep<Connector>) -> Result {
        connector.forget(bot.bot_id).await
    }

    #[hook(partition = |_| "telegram:webhooks".to_owned())]
    async fn connect_webhook(
        &self,
        request: On<TelegramWebhookRequested>,
        context: HookContext,
        connector: Dep<Connector>,
    ) -> Result {
        connector.connect(request.bot_id, context.final_attempt).await
    }

    #[hook]
    async fn link_account(&self, request: On<TelegramLinkRequested>, accounts: Dep<Accounts>) -> Result {
        accounts.link(&request).await
    }

    #[hook(external_write, silent_failure)]
    async fn answer_stranger(
        &self,
        stranger: On<TelegramStrangerWrote>,
        messenger: Dep<Messenger>,
    ) -> Result {
        messenger.explain_linking(stranger.place.clone(), stranger.reply_to).await
    }

    #[hook(external_write)]
    async fn post_requested(
        &self,
        request: On<TelegramMessageRequested>,
        messenger: Dep<Messenger>,
    ) -> Result {
        messenger.post(request.place.clone(), None, &request.text).await
    }

    #[hook(when = |request| request.turn.answered_by(NAME), silent_failure)]
    async fn show_typing(
        &self,
        request: On<BotTurnRequested>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let origin_id = request.turn.origin_event_id;
        let origin = events.get_as::<TelegramMessageReceived>(origin_id).await?;
        let origin = origin.ok_or(HookError::ReplyOrigin(origin_id))?;
        let typing = TelegramTypingExpired {
            place: origin.place(),
            message_id: origin.message_id,
            request_id: request.id(),
            refreshes: 0,
        };

        messenger.show_typing(typing, origin.direct).await
    }

    #[hook(silent_failure)]
    async fn keep_typing(
        &self,
        typing: On<TelegramTypingExpired>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let ended = events.exists_caused(typing.request_id, &TURN_OUTCOMES).await?;

        if ended || typing.refreshes >= TYPING_REFRESHES {
            return Ok(());
        }

        let refreshed =
            TelegramTypingExpired { refreshes: typing.refreshes + 1, ..typing.body().as_ref().clone() };
        messenger.show_typing(refreshed, true).await
    }
}
