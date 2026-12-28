mod clock;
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

use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use serde_json::{Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    ComposeRequest, ComposedTurn, ConnectionCheck, DeliveryAnswer, DeliveryRequest, EventQuestion, HookCall,
    PluginContext, PluginConversation, PluginEvent, PluginOccurrence, ResolvedTool, SubscriptionCheck,
    TurnOffer, WebAnswer, WebRequest,
};
use tanuki_plugin::{
    Core, Plugin, Refusal, Result, Tool, ToolAnswer, ToolCall, async_trait, database, parse, render,
};
use uuid::Uuid;

use crate::drive::{Created, Drive};
use crate::errors::Error;
use crate::events::{Change, GoogleDocCreated, GoogleDocRequested, GoogleDriveSyncRequested, read};
use crate::google::GoogleClients;
use crate::google::files::Listing;
use crate::push::PushVerifier;
use crate::schema::{
    Connection, GoogleDocCreate, GoogleDriveBotSettings, GoogleDriveSettings, GoogleId, SubscriptionDraft,
};
use crate::tools::{CREATE_DOCUMENT, LIST_WATCHES, READING};
use crate::watches::{SyncRequester, WatchService, author, compose, connections};

pub use crate::google::Endpoints;

const NAME: &str = "google_drive";
const INSTRUCTIONS: &str = include_str!("../prompts/google_drive.md.j2");
const CONNECTION_CHANGED: &str = "The bot connection changed before delivery.";

static FOLDER_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://drive\.google\.com/drive/(?:u/[0-9]+/)?folders/([A-Za-z0-9_-]+)/?(?:[?#].*)?$")
        .expect("the pattern is valid")
});

pub struct GoogleDrive {
    clients: GoogleClients,
    verifier: PushVerifier,
    database: OnceLock<PgPool>,
}

impl GoogleDrive {
    pub fn new(endpoints: Endpoints) -> Self {
        let http = endpoints.http();
        let verifier = PushVerifier::new(http.clone(), &endpoints);
        Self { clients: GoogleClients::new(http, &endpoints), verifier, database: OnceLock::new() }
    }

    fn database(&self) -> Result<&PgPool> {
        if let Some(pool) = self.database.get() {
            return Ok(pool);
        }

        let pool = database()?;
        Ok(self.database.get_or_init(|| pool))
    }

    fn watches<'a>(&'a self, core: &'a Core) -> Result<WatchService<'a>> {
        Ok(WatchService { db: self.database()?, core, clients: &self.clients })
    }

    async fn request_syncs(&self, call: &HookCall, core: &Core) -> Result<Vec<PluginEvent>> {
        let sync = SyncRequester { db: self.database()?, core, cause: &call.event };

        let requested = match call.hook.as_str() {
            "restore_watches" => {
                let mut requested = sync.renew().await?;
                requested.extend(sync.poll().await?);
                requested
            }
            "renew_watches" => sync.renew().await?,
            "poll_files" => sync.poll().await?,
            "assign_watches" => {
                let connection_id = require_id(&call.event, "connection_id")?;
                let previous = find_id(&call.event, "previous_connection_id");
                let previous = previous.filter(|previous| *previous != connection_id);
                sync.request([Some(connection_id), previous].into_iter().flatten())?
            }
            "refresh_connection" | "unassign_watches" => {
                sync.request([require_id(&call.event, "connection_id")?])?
            }
            "add_watch" | "remove_watch" => sync.request_for(require_id(&call.event, "bot_id")?).await?,
            hook => return Err(Refusal::refused(format!("no hook is named {hook:?}"))),
        };

        Ok(requested)
    }

    async fn deliver_requested(&self, event: &PluginOccurrence, core: &Core) -> Result<PluginEvent> {
        let GoogleDocRequested { binding, draft, source_id } = read(event)?;
        let check = json!({ "binding": binding, "tool": CREATE_DOCUMENT, "arguments": draft });
        let allowed: Value = core.ask("deliveries/require", &check).await.map_err(unsent)?;
        let assignment = connections::find_assignment(core, binding.bot_id).await.map_err(unsent)?;
        let assignment = assignment.ok_or_else(|| Refusal::refused(CONNECTION_CHANGED))?;
        let connection = &assignment.connection;
        let is_unchanged = connection.id == binding.connection_id
            && connection.updated_at()? == binding.connection_updated_at
            && assignment.assigned_at()? == binding.updated_at;

        if !is_unchanged {
            return Err(Refusal::refused(CONNECTION_CHANGED));
        }

        let draft: GoogleDocCreate = parse(allowed)?;
        let Created { file, folder } = Drive::open(&self.clients, assignment).create_document(draft).await?;
        let created = GoogleDocCreated {
            bot_id: binding.bot_id,
            connection_id: binding.connection_id,
            source_id,
            document: (&file).into(),
            folder,
            created_by: None,
        };

        created.event()
    }
}

impl Default for GoogleDrive {
    fn default() -> Self {
        Self::new(Endpoints::default())
    }
}

#[async_trait]
impl Plugin for GoogleDrive {
    async fn start(&self) -> Result {
        self.database().map(drop)
    }

    fn tools(&self) -> Vec<Tool> {
        tools::tools()
    }

    async fn turn(&self, context: PluginContext) -> Result<TurnOffer> {
        let assignment = tools::assigned(&context)?;
        let settings = &assignment.connection.settings;
        let instructions = render(
            INSTRUCTIONS,
            json!({
                "subject": settings.subject.as_deref(),
                "client_email": &*assignment.connection.credential.client_email,
                "drives": assignment.bot_settings.drives.iter().map(|drive| &**drive).collect::<Vec<_>>(),
                "all_drives": assignment.bot_settings.all_drives,
                "read_only": settings.read_only,
                "notifications": settings.notifications.is_some(),
            }),
        )?;

        Ok(TurnOffer {
            instructions: Some(instructions),
            tools: settings.read_only.then(|| READING.map(str::to_owned).into()),
            servers: Vec::new(),
        })
    }

    async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        if call.name != LIST_WATCHES {
            return tools::call(&self.clients, &call).await;
        }

        let core = Core::of(&call.context)?;
        ToolAnswer::new(&self.watches(&core)?.status(&call.context.bot).await?)
    }

    async fn resolve(&self, call: ToolCall) -> Result<Option<ResolvedTool>> {
        tools::resolve(&self.clients, call).await
    }

    async fn check(&self, connection: ConnectionCheck) -> Result {
        let google = self.clients.open(Connection::to_check(connection)?);
        let listing = Listing { query: "trashed = false", page_size: 1, ..Listing::default() };

        google.list_files(&listing).await.map_err(Error::from)?;
        Ok(())
    }

    async fn deliver(&self, delivery: DeliveryRequest) -> Result<DeliveryAnswer> {
        let Some(connection) = delivery.context.connection else {
            return Ok(DeliveryAnswer::default());
        };
        let settings: GoogleDriveSettings = parse(Value::Object(connection.settings))?;
        let bot_settings: GoogleDriveBotSettings = parse(Value::Object(connection.bot_settings))?;

        if settings.read_only || !bot_settings.allows_any() {
            return Ok(DeliveryAnswer::default());
        }

        let DeliveryRequest { target, text, title, .. } = delivery;
        let folder = FOLDER_LINK.captures(&target).map_or(target.as_str(), |link| link.extract::<1>().1[0]);

        if GoogleId::try_from(folder.to_owned()).is_err() {
            return Ok(DeliveryAnswer::default());
        }

        let arguments = GoogleDocCreate::prepare(title, folder.to_owned(), text)?;
        Ok(DeliveryAnswer { arguments: Some(arguments) })
    }

    async fn hook(&self, call: HookCall) -> Result<Vec<PluginEvent>> {
        let core = Core::from(call.core.clone());

        match call.hook.as_str() {
            "create_document" => Ok(vec![self.deliver_requested(&call.event, &core).await?]),
            "sync_watches" => {
                let GoogleDriveSyncRequested { connection_id } = read(&call.event)?;
                Ok(self.watches(&core)?.synchronize(connection_id, call.operation_id).await?)
            }
            "dispatch_change" => Ok(self.watches(&core)?.dispatch(&call.event).await?.into_iter().collect()),
            _ => self.request_syncs(&call, &core).await,
        }
    }

    async fn receive(&self, request: WebRequest) -> Result<WebAnswer> {
        routes::answer(routes::receive(&self.verifier, request).await)
    }

    async fn request(&self, request: WebRequest) -> Result<WebAnswer> {
        routes::answer(routes::list_folders(&self.clients, request).await)
    }

    async fn compose(&self, request: ComposeRequest) -> Result<Option<ComposedTurn>> {
        Ok(compose(&Core::from(request.core), &self.clients, &request.event, &request.bot).await?)
    }

    async fn related(&self, question: EventQuestion) -> Result<Option<Uuid>> {
        let (Some(bot), Some(change)) = (question.bot, Change::read(&question.event)?) else {
            return Ok(None);
        };
        let core = Core::from(question.core);

        for key in change.origin_keys() {
            let written = core.find_event(&key).await?.filter(|written| author(written) == Some(bot.id));

            if let Some(source_id) = written.and_then(|written| find_id(&written, "source_id")) {
                return Ok(Some(source_id));
            }
        }

        Ok(None)
    }

    async fn conversation(&self, question: EventQuestion) -> Result<Option<PluginConversation>> {
        Ok(Change::read(&question.event)?.map(|change| change.conversation()))
    }

    async fn refuses(&self, check: SubscriptionCheck) -> Result<Option<String>> {
        let core = Core::from(check.core);
        let draft: SubscriptionDraft = parse(Value::Object(check.subscription))?;
        let refusal = watches::refuses(&core, &self.clients, &check.bot, &draft).await?;

        Ok(refusal.map(str::to_owned))
    }
}

fn find_id(event: &PluginOccurrence, field: &str) -> Option<Uuid> {
    event.data.get(field)?.as_str()?.parse().ok()
}

fn require_id(event: &PluginOccurrence, field: &str) -> Result<Uuid> {
    find_id(event, field).ok_or_else(|| Refusal::permanent(format!("{} has no {field}", event.event_type)))
}

fn unsent(error: impl Into<Refusal>) -> Refusal {
    let mut refusal = error.into();
    refusal.0.unwritten = true;
    refusal
}
