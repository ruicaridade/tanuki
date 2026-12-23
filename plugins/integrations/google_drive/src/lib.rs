mod documents;
mod drive;
mod errors;
mod events;
mod google;
mod models;
mod push;
mod queries;
mod routes;
mod schema;
mod tools;
mod watches;

use std::sync::LazyLock;

use axum::extract::Request;
use axum::response::IntoResponse;
use chrono::TimeDelta;
use include_dir::{Dir, include_dir};
use regex::Regex;
use rust_embed::Embed;
use serde_json::json;
use tanuki::http::{OpenApiRouter, RequestError, StatusCode, header, read_body};
use tanuki::prelude::*;
use tanuki::prompts::Prompts;
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::subscription::SubscriptionCreate;
use tanuki::schema::turn::TurnInput;
use tanuki::schema::workflow::WorkflowDelivery;
use tanuki::schema::{Invalid, parse};
use tanuki::services::{Deliveries, DeliveryCheck};
use tanuki::tool::ToolSpec;

use crate::drive::Drive;
use crate::events::{
    ChangeKind, DriveChange, GoogleDocCreated, GoogleDocRequested, GoogleDriveFileUploaded,
    GoogleDriveNotificationReceived, GoogleDriveSyncRequested,
};
use crate::google::GoogleClients;
use crate::google::files::Listing;
use crate::push::{Push, PushVerifier};
use crate::schema::{GoogleDocCreate, GoogleDriveBotSettings, GoogleDriveCredential, GoogleDriveSettings};
use crate::tools::{ReadTool, WatchTool, WriteTool};
use crate::watches::{SyncRequests, WatchService};

pub use crate::google::Endpoints;

const NAME: &str = "google_drive";
const RENEWAL: &str = "google_drive.watches";
const POLL: &str = "google_drive.poll";
const CREATE_DOCUMENT: &str = "create_google_doc";
const BODY_LIMIT: usize = 1024 * 1024;
const TOKEN_SLACK: TimeDelta = TimeDelta::minutes(2);

static MIGRATIONS: Migrator = sqlx::migrate!();
static SKILLS: Dir = include_dir!("$CARGO_MANIFEST_DIR/skills");
static TEMPLATES: Dir = include_dir!("$CARGO_MANIFEST_DIR/prompts");
static PROMPTS: LazyLock<Prompts> = LazyLock::new(|| Prompts::embedded(&TEMPLATES));
static FOLDER_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://drive\.google\.com/drive/(?:u/[0-9]+/)?folders/([A-Za-z0-9_-]+)/?(?:[?#].*)?$")
        .expect("the pattern is valid")
});

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Dashboard;

#[plugin(
    "google_drive",
    roles(
        DashboardFrontend,
        DashboardRoutes,
        EventSource,
        Integration,
        IntegrationAction,
        Observer,
        TurnSource
    )
)]
#[derive(Default)]
pub struct GoogleDrive {
    endpoints: Endpoints,
}

impl GoogleDrive {
    pub fn new(endpoints: Endpoints) -> Self {
        Self { endpoints }
    }
}

#[async_trait]
impl Plugin for GoogleDrive {
    fn permissions(&self) -> Vec<ToolPermission> {
        [ReadTool::permissions(), WriteTool::permissions(), WatchTool::permissions()].concat()
    }

    fn skills(&self) -> Vec<SkillDirectory> {
        vec![SkillDirectory::embedded(&SKILLS).connected()]
    }

    fn migrations(&self) -> Option<&'static Migrator> {
        Some(&MIGRATIONS)
    }

    fn simulation_tools(&self) -> Vec<&'static [ToolSpec]> {
        vec![ReadTool::declared()]
    }

    fn schedules(&self) -> Vec<Schedule> {
        vec![Schedule::new(RENEWAL, "0 0 * * * *"), Schedule::new(POLL, "0 * * * * *")]
    }

    fn routes(&self) -> OpenApiRouter {
        routes::router()
    }

    async fn start(&self, starting: &mut Starting) -> Result {
        let http = self.endpoints.http()?;
        let turn_timeout = TimeDelta::seconds(starting.context.settings.turn_timeout.cast_signed());

        starting.supply(Arc::new(PushVerifier::new(http.clone(), &self.endpoints)));
        starting.supply(Arc::new(GoogleClients::new(http, &self.endpoints, turn_timeout + TOKEN_SLACK)));
        Ok(())
    }
}

#[async_trait]
impl Integration for GoogleDrive {
    type Credential = GoogleDriveCredential;
    type Settings = GoogleDriveSettings;
    type BotSettings = GoogleDriveBotSettings;

    const CHECKABLE: bool = true;

    fn description(&self) -> String {
        "Google Drive through a service account: search and read Docs, Sheets, Slides, Office files and \
        PDFs with their comments and suggestions, move files to and from the bot's workspace, and \
        optionally upload, replace, create Docs and comment"
            .to_owned()
    }

    async fn check_connection(
        &self,
        credential: GoogleDriveCredential,
        settings: GoogleDriveSettings,
    ) -> Result {
        let clients = GoogleClients::new(self.endpoints.http()?, &self.endpoints, TOKEN_SLACK);
        let google = clients.open(Uuid::new_v4(), credential, &settings);
        let listing = Listing { query: "trashed = false", page_size: 1, ..Listing::default() };

        google.list_files(&listing).await?;
        Ok(())
    }

    async fn integrate(
        &self,
        scope: &Scope,
        _context: &ToolContext,
        connection: ActiveConnection<Self>,
    ) -> Result<PluginTurn> {
        let instructions = PROMPTS.render(
            "google_drive.md.j2",
            json!({
                "subject": connection.settings.subject,
                "client_email": connection.credential.client_email,
                "drives": connection.bot_settings.drives,
                "all_drives": connection.bot_settings.all_drives,
                "read_only": connection.settings.read_only,
                "notifications": connection.settings.notifications.is_some(),
            }),
        )?;
        let (connection_id, read_only) = (connection.id, connection.settings.read_only);
        let drive = Drive::open(&*scope.get::<GoogleClients>().await?, connection);

        let mut turn = PluginTurn::default()
            .instructions(instructions)
            .require(CREATE_DOCUMENT, drive.requirements("folder"))
            .require("upload_google_drive_file", drive.requirements("folder"))
            .require("update_google_drive_file", drive.requirements("file"))
            .require("add_google_drive_comment", drive.requirements("file"))
            .tool(Arc::new(ReadTool::new(drive.clone())))
            .tool(Arc::new(WatchTool::new(scope.get().await?)));

        if !read_only {
            turn = turn.tool(Arc::new(WriteTool::new(drive, connection_id)));
        }

        Ok(turn)
    }
}

impl ActionInfo for GoogleDrive {
    fn action_label(&self) -> Option<&'static str> {
        Some("Create Google Doc")
    }

    fn title_label(&self) -> Option<&'static str> {
        Some("Document title")
    }

    fn target_hint(&self) -> &'static str {
        "Paste a Google Drive folder link or ID. Each run creates a new document."
    }

    fn receipt(&self) -> Option<&'static Kind> {
        Some(GoogleDocCreated::kind())
    }
}

#[async_trait]
impl IntegrationAction for GoogleDrive {
    fn delivery_permission(&self) -> ToolPermission {
        let mut permissions = WriteTool::permissions().into_iter();
        permissions
            .find(|permission| *permission.name == *CREATE_DOCUMENT)
            .expect("the write tools create documents")
    }

    async fn prepare(
        &self,
        _scope: &Scope,
        binding: BotConnectionVersion,
        settings: GoogleDriveSettings,
        bot_settings: GoogleDriveBotSettings,
        delivery: WorkflowDelivery,
    ) -> Result<Option<Occurrence>> {
        if settings.read_only || !bot_settings.allows_any() {
            return Ok(None);
        }

        let WorkflowDelivery { target, text, title, source_id } = delivery;
        let folder = FOLDER_LINK.captures(&target).map_or(target.as_str(), |link| link.extract::<1>().1[0]);
        let draft = GoogleDocCreate {
            name: title.try_into().map_err(|reason: String| Invalid::new("name", reason))?,
            folder: folder.parse().map_err(|reason: String| Invalid::new("folder", reason))?,
            markdown: text.try_into().map_err(|reason: String| Invalid::new("markdown", reason))?,
        };

        Ok(Some(GoogleDocRequested { binding, draft, source_id }.into_occurrence()))
    }
}

impl DashboardRoutes for GoogleDrive {
    fn dashboard_routes(&self) -> OpenApiRouter {
        OpenApiRouter::new().nest("/google_drive", routes::router())
    }
}

impl DashboardFrontend for GoogleDrive {
    fn dashboard_assets(&self) -> DashboardAssets {
        DashboardAssets::of::<Dashboard>()
    }
}

#[async_trait]
impl EventSource for GoogleDrive {
    async fn receive(&self, scope: &Scope, request: Request) -> Result<Ingress> {
        let (parts, body) = request.into_parts();
        let push = Push::read(&read_body(body, BODY_LIMIT).await?)?;

        let pushed = queries::list_pushed_connections(scope.db(), &push.subscription).await?;
        let [connection] = pushed.as_slice() else {
            return Err(RequestError::Unauthenticated.into());
        };
        let settings: GoogleDriveSettings = parse(connection.settings.0.clone().into())?;
        let notifications = settings.notifications.ok_or(RequestError::Unauthenticated)?;
        let authorization = parts.headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());

        scope.get::<PushVerifier>().await?.verify(authorization, &notifications).await?;
        Ok(Ingress { response: StatusCode::NO_CONTENT.into_response(), events: push.events(connection.id)? })
    }
}

#[async_trait]
impl TurnSource for GoogleDrive {
    async fn compose_turn(&self, scope: &Scope, event: &Occurrence, bot: &Bot) -> Result<Option<TurnInput>> {
        match event.on::<dyn DriveChange>() {
            Some(change) => scope.get::<WatchService>().await?.compose(&change, bot).await,
            None => Ok(None),
        }
    }

    async fn initiator(&self, _scope: &Scope, _event: &Occurrence) -> Result<Option<TurnInitiator>> {
        Ok(None)
    }
}

#[async_trait]
impl Observer for GoogleDrive {
    fn supports_external_delivery(&self) -> bool {
        true
    }

    async fn related_event(
        &self,
        scope: &Scope,
        event: &Occurrence,
        bot: &Bot,
    ) -> Result<Option<Occurrence>> {
        let Some(reported) = event.on::<dyn DriveChange>() else {
            return Ok(None);
        };
        let change = reported.change();
        let events = scope.events();
        let keys = [
            GoogleDriveFileUploaded::key(change.connection_id, &change.file_id),
            GoogleDocCreated::key(change.connection_id, &change.file_id),
        ];

        for key in keys {
            let Some(written) = events.log().find(scope.db(), &key).await? else {
                continue;
            };
            let uploaded = written.on::<GoogleDriveFileUploaded>().and_then(|file| file.source_id);
            let created = written.on::<GoogleDocCreated>().and_then(|document| document.source_id);

            if written.acting_bot() == Some(bot.id)
                && let Some(source_id) = uploaded.or(created)
            {
                return events.get(source_id).await;
            }
        }

        Ok(None)
    }

    async fn refuses(&self, scope: &Scope, bot: &Bot, draft: &SubscriptionCreate) -> Result<Option<String>> {
        let refusal = scope.get::<WatchService>().await?.refuses(bot, draft).await?;
        Ok(refusal.map(str::to_owned))
    }
}

#[hooks]
impl GoogleDrive {
    #[hook(external_write)]
    async fn create_document(
        &self,
        request: On<GoogleDocRequested>,
        drive: Dep<Drive>,
        deliveries: Dep<dyn Deliveries>,
        events: EventSink,
    ) -> Result {
        let GoogleDocRequested { binding, draft, source_id } = (**request.body()).clone();
        let folder = draft.folder.to_string();
        let check = DeliveryCheck {
            bot_id: binding.bot_id,
            plugin: NAME.to_owned(),
            binding: Some(binding.clone()),
            permission: self.delivery_permission(),
            arguments: serde_json::from_value(serde_json::to_value(draft)?)?,
            requirements: drive.clone().into_inner().requirements("folder"),
        };

        let draft: GoogleDocCreate = parse(deliveries.require(check).await?.into())?;
        let document = drive.create_document(draft).await?;
        let created = GoogleDocCreated {
            bot_id: binding.bot_id,
            connection_id: binding.connection_id,
            source_id,
            document: (&document).into(),
            folder,
            created_by: None,
        };
        let key = GoogleDocCreated::key(binding.connection_id, &document.id);

        events.emit(created.draft().keyed(key)).await?;
        Ok(())
    }

    #[hook]
    async fn restore_watches(&self, _started: On<TanukiStarted>, sync: SyncRequests) -> Result {
        sync.renew().await?;
        sync.poll().await
    }

    #[hook(when = |schedule| schedule.name == RENEWAL)]
    async fn renew_watches(&self, _schedule: On<ScheduleFired>, sync: SyncRequests) -> Result {
        sync.renew().await
    }

    #[hook(when = |schedule| schedule.name == POLL)]
    async fn poll_files(&self, _schedule: On<ScheduleFired>, sync: SyncRequests) -> Result {
        sync.poll().await
    }

    #[hook(when = |connection| connection.plugin == NAME)]
    async fn refresh_connection(&self, connection: On<ConnectionUpdated>, sync: SyncRequests) -> Result {
        sync.request(connection.connection_id).await
    }

    #[hook(when = |assigned| assigned.plugin == NAME)]
    async fn assign_watches(&self, assigned: On<BotConnectionAssigned>, sync: SyncRequests) -> Result {
        sync.request(assigned.connection_id).await?;

        match assigned.previous_connection_id.filter(|previous| *previous != assigned.connection_id) {
            Some(previous) => sync.request(previous).await,
            None => Ok(()),
        }
    }

    #[hook(when = |unassigned| unassigned.plugin == NAME)]
    async fn unassign_watches(&self, unassigned: On<BotConnectionUnassigned>, sync: SyncRequests) -> Result {
        sync.request(unassigned.connection_id).await
    }

    #[hook(when = |subscription| ChangeKind::of_event(&subscription.event_type).is_some())]
    async fn add_watch(&self, subscription: On<BotSubscriptionCreated>, sync: SyncRequests) -> Result {
        sync.request_for(subscription.bot_id).await
    }

    #[hook(when = |subscription| ChangeKind::of_event(&subscription.event_type).is_some())]
    async fn remove_watch(&self, subscription: On<BotSubscriptionDeleted>, sync: SyncRequests) -> Result {
        sync.request_for(subscription.bot_id).await
    }

    #[hook(partition = |request| format!("drive:{}", request.connection_id))]
    async fn sync_watches(
        &self,
        request: On<GoogleDriveSyncRequested>,
        watches: Dep<WatchService>,
    ) -> Result {
        watches.synchronize(request.connection_id).await
    }

    #[hook(partition = |change| format!("drive:{}:{}", change.connection_id, change.file_id))]
    async fn dispatch_change(
        &self,
        change: On<GoogleDriveNotificationReceived>,
        watches: Dep<WatchService>,
    ) -> Result {
        watches.dispatch(&change).await
    }
}
