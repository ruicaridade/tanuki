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
use crate::api::PhotonApi;
use crate::connection::{PhotonCredential, PhotonSettings, Project};
use crate::connector::{Connector, listens_to_itself};
use crate::errors::MessageError;
use crate::intake::{Intake, Recipient};
use crate::messenger::Messenger;
use crate::signature::Signature;

pub use crate::events::*;

const NAME: &str = "imessage";
const ADDRESS: &str = "https://api.photon.codes";
const MESSAGE_CHARACTERS: usize = 32_000;
const BODY_LIMIT: usize = 512 * 1024;
const TYPING_REFRESHES: u32 = 40;

static MIGRATIONS: Migrator = sqlx::migrate!();
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));

#[plugin(
    "imessage",
    roles(Integration, EventSource, TurnSource, Observer, Channels, ReplyChannel, DashboardRoutes)
)]
pub struct Imessage {
    api: Arc<PhotonApi>,
}

impl Imessage {
    pub fn at(address: impl Into<String>) -> Result<Self> {
        Ok(Self { api: Arc::new(PhotonApi::new(address)?) })
    }
}

impl Load for Imessage {
    fn load() -> Result<Self> {
        Self::at(ADDRESS)
    }
}

#[async_trait]
impl Plugin for Imessage {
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
impl Integration for Imessage {
    type Credential = PhotonCredential;
    type Settings = PhotonSettings;
    type BotSettings = NoSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "iMessage through Photon, with a number of its own that people write to".to_owned()
    }

    async fn check_connection(&self, credential: PhotonCredential, settings: PhotonSettings) -> Result {
        let project = Project::new(credential, settings);
        self.api.find_line(&project, "").await?;
        self.api.list_destinations(&project).await?;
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
impl EventSource for Imessage {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let (head, body) = request.into_parts();
        let recipient: Query<Recipient> =
            Query::try_from_uri(&head.uri).map_err(|_| MessageError::Unverified)?;
        let signature = Signature::read(&head.headers).ok_or(MessageError::Unverified)?;
        let body = read_body(body, BODY_LIMIT).await?;

        let intake = scope.get::<Intake>().await?;
        let event = intake.read(recipient.bot, &signature, &body).await?;
        Ok(Ingress { response: StatusCode::OK.into_response(), events: event.into_iter().collect() })
    }
}

#[async_trait]
impl TurnSource for Imessage {
    async fn compose_turn(&self, _: &Scope, event: &Occurrence, _: &Bot) -> Result<Option<TurnInput>> {
        let message = event.on::<ImessageReceived>().ok_or(MessageError::Event)?;
        Ok(Some(TurnInput {
            addressed: true,
            ..TurnInput::new(
                PROMPTS.render("context.md.j2", json!({}))?,
                PROMPTS.render("message.md.j2", json!(&*message))?,
            )
        }))
    }

    async fn initiator(&self, scope: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let Some(message) = event.on::<ImessageReceived>() else {
            return Ok(None);
        };

        let owner = queries::find_account_owner(scope.db(), &message.handle).await?;
        Ok(owner.map(|user_id| TurnInitiator { user_id: Some(user_id), identity: None }))
    }
}

#[async_trait]
impl Observer for Imessage {
    async fn refuses(&self, _: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        let refused = !listens_to_itself(bot, &draft.filter);
        Ok(refused.then(|| format!("filter on bot_id, equal to {}, which is you", bot.id)))
    }
}

#[async_trait]
impl ReplyChannel for Imessage {
    type Origin = ImessageReceived;

    fn reply_receipt(&self) -> Option<&'static Kind> {
        Some(ImessagePosted::kind())
    }

    async fn replies(&self, scope: &Scope) -> Result<Dep<dyn Replies<ImessageReceived>>> {
        scope.get().await
    }
}

impl ActionInfo for Imessage {
    fn target_hint(&self) -> &'static str {
        "Paste a chat's pho_spc_… and its line's pho_usr_…, with a / between them."
    }
}

#[async_trait]
impl Channels for Imessage {
    fn posting(&self) -> Posting {
        let permission = ToolPermission {
            external_write: false,
            ..ToolPermission::new(
                "send_imessage",
                "Write in an iMessage chat it's in, other than the one it's answering.",
            )
        };

        Posting {
            permission: permission.arguments(["space_id", "line_id", "text"]),
            max_characters: Some(MESSAGE_CHARACTERS),
            files: None,
        }
    }

    fn conversation_target(&self, event: &Occurrence) -> Option<String> {
        Some(event.on::<ImessageReceived>()?.place().target())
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

        let arguments = json!({ "space_id": place.space_id, "line_id": place.line_id });

        Ok(Some(OpenedChannel {
            target: place.target(),
            arguments: serde_json::from_value(arguments)?,
            requirements: ToolRequirements::default(),
        }))
    }

    async fn post(&self, scope: &Scope, message: &On<BotMessageRequested>, target: &str) -> Result {
        let place = Place::read(message.bot_id, target).ok_or(MessageError::Event)?;
        scope.get::<Messenger>().await?.post(place, &message.text).await
    }
}

impl DashboardRoutes for Imessage {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/imessage", routes::router())
    }
}

#[hooks]
impl Imessage {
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
        connector.request(assigned.bot_id).await?;

        match assigned.previous_connection_id {
            Some(previous) => connector.request_sharing(previous).await,
            None => Ok(()),
        }
    }

    #[hook(when = |updated| updated.plugin == NAME)]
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

    #[hook(partition = |_| "imessage:webhooks".to_owned())]
    async fn connect_webhook(
        &self,
        request: On<ImessageWebhookRequested>,
        context: HookContext,
        connector: Dep<Connector>,
    ) -> Result {
        connector.connect(request.bot_id, context.final_attempt).await
    }

    #[hook]
    async fn link_account(&self, request: On<ImessageLinkRequested>, accounts: Dep<Accounts>) -> Result {
        accounts.link(&request).await
    }

    #[hook(external_write, silent_failure)]
    async fn answer_stranger(
        &self,
        stranger: On<ImessageStrangerWrote>,
        messenger: Dep<Messenger>,
    ) -> Result {
        messenger.explain_linking(stranger.place.clone()).await
    }

    #[hook(external_write)]
    async fn post_requested(&self, request: On<ImessageRequested>, messenger: Dep<Messenger>) -> Result {
        messenger.post(request.place.clone(), &request.text).await
    }

    #[hook(when = |request| request.turn.answered_by(NAME), silent_failure)]
    async fn show_typing(
        &self,
        request: On<BotTurnRequested>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let origin_id = request.turn.origin_event_id;
        let origin = events.get_as::<ImessageReceived>(origin_id).await?;
        let origin = origin.ok_or(HookError::ReplyOrigin(origin_id))?;
        let typing = ImessageTypingExpired { place: origin.place(), request_id: request.id(), refreshes: 0 };

        messenger.show_typing(typing).await
    }

    #[hook(silent_failure)]
    async fn keep_typing(
        &self,
        typing: On<ImessageTypingExpired>,
        events: EventSink,
        messenger: Dep<Messenger>,
    ) -> Result {
        let ended = events.exists_caused(typing.request_id, &TURN_OUTCOMES).await?;

        if ended || typing.refreshes >= TYPING_REFRESHES {
            return Ok(());
        }

        let refreshed =
            ImessageTypingExpired { refreshes: typing.refreshes + 1, ..typing.body().as_ref().clone() };
        messenger.show_typing(refreshed).await
    }
}
