use std::time::Duration;

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tanuki::avatars;
use tanuki::clock::utc_now;
use tanuki::http::{Json, Query, RequestError, Router, StatusCode, post, read_body_within};
use tanuki::prelude::*;
use tanuki::protocol::{
    ConnectionAssignment, ConnectionVersion, LARGEST_PLUGIN_MESSAGE, PluginBot, PluginConnection,
    PluginEvent, PluginFailure, PluginOccurrence, PluginPermission, PluginUser, ToolDecision,
};
use tanuki::queries::{bot as bots, control as controls};
use tanuki::schema::JsonObject;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::avatar::BotAvatar;
use tanuki::schema::connection::{
    BotConnectionUpdate, BotConnectionVersion, ConnectionCreate, ConnectionName,
};
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionFilter};
use tanuki::secrets::{SecretError, SecretSeal};
use tanuki::services::{
    Access as BotAccess, Author, Bots, ConnectionResolver, Connections, Deliveries, DeliveryCheck,
    MessageFiles, Notices, Subscriptions, TurnHistory, WorkspaceError, WorkspaceFiles,
};
use tanuki::turn::{KeepingExisting, ToolRequirements, TurnWorkspace};

use crate::hosted::access::{Access, Grant};
use crate::hosted::events::{About, describe};
use crate::hosted::plugin::{HostedPlugin, unseal};
use crate::hosted::tools::{read_permission, show_decision};
use crate::hosted::web::describe_user;
use crate::policy::governance;
use crate::queries::{
    connection as connections, event as records, subscription as subscriptions, user as users,
};

const WRITE_LIMIT: usize = 50 * 1024 * 1024;
const WRITE_DEADLINE: Duration = Duration::from_mins(5);

#[derive(Debug, thiserror::Error, Failure)]
enum QuestionError {
    #[error("there's no such bot")]
    #[failure(status = NOT_FOUND, permanent, unwritten, name = "PluginBotNotFoundError")]
    NoBot,
    #[error("there's no such event")]
    #[failure(status = NOT_FOUND, permanent, unwritten, name = "PluginEventNotFoundError")]
    NoEvent,
    #[error("{0:?} isn't one of the plugin's own")]
    #[failure(status = FORBIDDEN, permanent, unwritten, name = "PluginQuestionRefusedError")]
    NotOwn(String),
    #[error("this call can't {0}")]
    #[failure(status = FORBIDDEN, permanent, unwritten, name = "PluginQuestionRefusedError")]
    NotNow(&'static str),
    #[error("the sealed value can't be read with this key")]
    #[failure(permanent, unwritten, name = "PluginValueUnreadableError")]
    Unreadable,
}

#[derive(Clone)]
struct Caller {
    plugin: HostedPlugin,
    grant: Grant,
    scope: Scope,
}

#[schema]
struct AboutBot {
    bot_id: Uuid,
}

#[schema]
struct ListBots {
    #[serde(default)]
    usable_by: Option<Uuid>,
}

#[schema]
struct AskAccess {
    bot_id: Uuid,
    user_id: Uuid,
}

#[schema]
struct FindUser {
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    user_id: Option<Uuid>,
}

#[schema]
struct FindLinked {
    external_id: String,
}

#[schema]
struct Nothing {}

#[schema]
struct NewConnection {
    name: ConnectionName,
    credential: JsonObject,
    #[serde(default)]
    settings: JsonObject,
    bot_id: Uuid,
    #[serde(default)]
    bot_settings: JsonObject,
    user_id: Uuid,
}

#[schema]
struct AboutEvent {
    event_id: Uuid,
}

#[schema]
struct FindEvent {
    key: String,
}

#[schema]
struct ListCaused {
    causation_id: Uuid,
    #[garde(length(max = 100))]
    types: Vec<String>,
}

#[schema]
struct EmitEvents {
    events: Vec<Value>,
}

#[schema]
struct EnsureSubscription {
    bot_id: Uuid,
    #[garde(dive)]
    subscription: SubscriptionCreate,
}

#[schema]
struct ListSubscriptions {
    #[garde(length(max = 100))]
    event_types: Vec<String>,
}

#[derive(Serialize)]
struct SubscriptionAnswer {
    id: Uuid,
    bot_id: Uuid,
    event_type: String,
    filter: SubscriptionFilter,
    created_at: DateTime<Utc>,
}

#[schema]
struct FindTurn {
    bot_id: Uuid,
    conversation_key: String,
}

#[schema]
struct TellRequester {
    event_id: Uuid,
    #[garde(length(min = 1, max = 4000))]
    text: String,
    #[garde(length(min = 1, max = 100))]
    topic: String,
}

#[schema]
struct SealValue {
    value: String,
}

#[schema]
struct OpenValue {
    sealed: String,
}

#[schema]
struct ReadFile {
    file: MessageFile,
}

#[schema]
struct ReadWorkspace {
    path: String,
    #[garde(range(max = 100 * 1024 * 1024))]
    limit: usize,
}

#[schema]
struct WorkspacePath {
    path: String,
}

#[schema]
struct RequireDelivery {
    binding: BotConnectionVersion,
    tool: String,
    arguments: JsonObject,
}

#[schema]
struct DecideTools {
    bot_id: Uuid,
    #[garde(length(max = 1000))]
    permissions: Vec<Value>,
}

#[schema]
struct DrawAvatar {
    avatar: BotAvatar,
    #[garde(range(min = 1, max = 1024))]
    size: u32,
}

#[derive(Serialize)]
struct BotProfile {
    #[serde(flatten)]
    bot: PluginBot,
    description: String,
    avatar: BotAvatar,
}

pub fn router() -> Router {
    let questions = Router::new()
        .route("/bots/find", question(find_bot))
        .route("/bots/list", question(list_bots))
        .route("/bots/describe", question(describe_bot))
        .route("/bots/may-use", question(may_use))
        .route("/bots/may-edit", question(may_edit))
        .route("/users/find", question(find_user))
        .route("/users/linked", question(find_linked_user))
        .route("/connections/of-bot", question(find_connection))
        .route("/connections/list", question(list_connections))
        .route("/connections/assignments", question(list_assignments))
        .route("/connections/create", question(create_connection))
        .route("/events/get", question(get_event))
        .route("/events/find", question(find_event))
        .route("/events/caused", question(list_caused))
        .route("/events/emit", question(emit_events))
        .route("/subscriptions/ensure", question(ensure_subscription))
        .route("/subscriptions/list", question(list_subscriptions))
        .route("/turns/last", question(find_last_turn))
        .route("/notices/tell-requester", question(tell_requester))
        .route("/secrets/seal", question(seal))
        .route("/secrets/open", question(open))
        .route("/deliveries/require", question(require_delivery))
        .route("/permissions/granted", question(list_granted))
        .route("/permissions/decide", question(decide_tools))
        .route("/avatars/draw", question(draw_avatar))
        .route("/files/read", raw(read_file))
        .route("/workspace/read", raw(read_workspace))
        .route("/workspace/write", post(write_workspace));

    Router::new().nest("/plugin-api", questions).layer(DefaultBodyLimit::max(LARGEST_PLUGIN_MESSAGE))
}

fn question<Q, A, Run, Answer>(run: Run) -> MethodRouter
where
    Q: DeserializeOwned + garde::Validate<Context = ()> + Send + 'static,
    A: Serialize + 'static,
    Run: Fn(Caller, Q) -> Answer + Clone + Send + Sync + 'static,
    Answer: Future<Output = Result<A>> + Send + 'static,
{
    post(move |request: Request| {
        let run = run.clone();

        async move {
            let answered = async {
                let (caller, question) = read(request).await?;
                let answer =
                    run(caller.clone(), question).await.map(|answer| Json(answer).into_response())?;
                caller.scope.db().commit().await?;
                Ok(answer)
            };
            answered.await.unwrap_or_else(refuse)
        }
    })
}

fn raw<Q, Run, Answer>(run: Run) -> MethodRouter
where
    Q: DeserializeOwned + garde::Validate<Context = ()> + Send + 'static,
    Run: Fn(Caller, Q) -> Answer + Clone + Send + Sync + 'static,
    Answer: Future<Output = Result<Bytes>> + Send + 'static,
{
    post(move |request: Request| {
        let run = run.clone();

        async move {
            let answered = async {
                let (caller, question) = read(request).await?;
                Ok(run(caller, question).await?.into_response())
            };
            answered.await.unwrap_or_else(refuse)
        }
    })
}

async fn read<Q>(request: Request) -> Result<(Caller, Q)>
where
    Q: DeserializeOwned + garde::Validate<Context = ()>,
{
    let (mut parts, body) = request.into_parts();
    let caller = Caller::identify(&mut parts).await?;
    let Json(question) = Json::<Q>::from_request(Request::from_parts(parts, body), &()).await?;
    Ok((caller, question))
}

fn refuse(error: Error) -> Response {
    let internal = error.internal();
    let known = if internal { StatusCode::INTERNAL_SERVER_ERROR } else { StatusCode::UNPROCESSABLE_ENTITY };

    if internal {
        tanuki::tracing::error!(?error, "a plugin's question failed");
    }

    let is_file = matches!(error.find(), Some(WorkspaceError::File { .. }));
    let failure = PluginFailure {
        message: if internal { "Tanuki couldn't answer".to_owned() } else { error.to_string() },
        permanent: error.permanent() || is_file,
        unwritten: error.unwritten(),
    };
    (error.status().unwrap_or(known), Json(failure)).into_response()
}

impl Caller {
    async fn identify(parts: &mut Parts) -> Result<Self> {
        let scope = Scope::from_request_parts(parts, &()).await?;
        let token = parts.headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok());
        let token =
            token.and_then(|value| value.strip_prefix("Bearer ")).ok_or(RequestError::Unauthenticated)?;
        let access = scope.get::<Access>().await?;
        let (name, grant) = access.read(token).ok_or(RequestError::Unauthenticated)?;
        let context = scope.get::<Context>().await?;
        let plugin = context.registry.find(&name).and_then(HostedPlugin::of).cloned();

        Ok(Self { plugin: plugin.ok_or(RequestError::Unauthenticated)?, grant, scope })
    }

    fn db(&self) -> &Db {
        self.scope.db()
    }

    async fn acting(&self) -> Result<Scope> {
        let cause = match self.grant.cause {
            Some(cause) => self.find_event(cause).await?,
            None => None,
        };
        Ok(Scope::with(self.scope.container().clone(), self.db().clone(), cause))
    }

    async fn find_event(&self, event_id: Uuid) -> Result<Option<Occurrence>> {
        let record = records::find_event(self.db(), event_id).await?;
        let log = self.scope.events().log();
        record.map(|record| log.parse(&record.kind, record.payload.0)).transpose()
    }

    async fn see(&self, event_id: Uuid) -> Result<Option<Occurrence>> {
        match self.find_event(event_id).await? {
            Some(event) if self.plugin.may_see(&event)? => Ok(Some(event)),
            _ => Ok(None),
        }
    }

    async fn require_bot(&self, bot_id: Uuid) -> Result<Bot> {
        Ok(bots::find_bot_by_id(self.db(), bot_id).await?.ok_or(QuestionError::NoBot)?)
    }

    async fn allows(&self, asked: AskAccess, level: BotAccessLevel) -> Result<bool> {
        let Some(bot) = bots::find_bot_by_id(self.db(), asked.bot_id).await? else {
            return Ok(false);
        };
        let known = users::find_user(self.db(), asked.user_id).await?.is_some();
        Ok(known && self.scope.get::<dyn BotAccess>().await?.allows(&bot, Some(asked.user_id), level).await?)
    }

    async fn describe(&self, user: Option<User>) -> Result<Option<PluginUser>> {
        match user {
            Some(user) => Ok(Some(describe_user(&self.scope, &user).await?)),
            None => Ok(None),
        }
    }

    fn require_own(&self, event_type: &str) -> Result {
        match self.plugin.definition.kind(event_type) {
            Some(_) => Ok(()),
            None => Err(QuestionError::NotOwn(event_type.to_owned()).into()),
        }
    }

    async fn workspace(&self) -> Result<Workspace> {
        let granted = self.grant.workspace.ok_or(QuestionError::NotNow("use the bot's files"))?;
        let context = self.scope.get::<Context>().await?;
        let computers = context.registry.computers().ok_or(WorkspaceError::Missing)?;
        let shared = context.clone().into_inner();
        let files = TurnWorkspace::default();
        files.open(computers.open(&shared, granted.wanted()), granted.wanted());
        self.db().commit().await?;
        Ok(Workspace { files, keeps_existing: granted.keeps_existing })
    }
}

struct Workspace {
    files: TurnWorkspace,
    keeps_existing: bool,
}

async fn find_bot(caller: Caller, asked: AboutBot) -> Result<Option<PluginBot>> {
    let bot = bots::find_bot_by_id(caller.db(), asked.bot_id).await?;
    Ok(bot.map(|bot| caller.plugin.describe_bot(&bot)))
}

async fn list_bots(caller: Caller, asked: ListBots) -> Result<Vec<PluginBot>> {
    let mut found = caller.scope.get::<dyn Bots>().await?.list().await?;

    if let Some(user_id) = asked.usable_by {
        found = match users::find_user(caller.db(), user_id).await? {
            Some(_) => caller.scope.get::<dyn BotAccess>().await?.accessible(found, Some(user_id)).await?,
            None => Vec::new(),
        };
    }

    Ok(found.iter().map(|bot| caller.plugin.describe_bot(bot)).collect())
}

async fn describe_bot(caller: Caller, asked: AboutBot) -> Result<Option<BotProfile>> {
    let bot = bots::find_bot_by_id(caller.db(), asked.bot_id).await?;
    Ok(bot.map(|bot| BotProfile {
        bot: caller.plugin.describe_bot(&bot),
        description: bot.description,
        avatar: bot.avatar.0,
    }))
}

async fn may_use(caller: Caller, asked: AskAccess) -> Result<bool> {
    caller.allows(asked, BotAccessLevel::Use).await
}

async fn may_edit(caller: Caller, asked: AskAccess) -> Result<bool> {
    caller.allows(asked, BotAccessLevel::Edit).await
}

async fn find_user(caller: Caller, asked: FindUser) -> Result<Option<PluginUser>> {
    let user = match (asked.user_id, asked.email) {
        (Some(user_id), _) => users::find_user(caller.db(), user_id).await?,
        (None, Some(email)) => users::find_user_by_email(caller.db(), &email.trim().to_lowercase()).await?,
        (None, None) => None,
    };
    caller.describe(user).await
}

async fn find_linked_user(caller: Caller, asked: FindLinked) -> Result<Option<PluginUser>> {
    let label = caller.plugin.label();
    let user = tanuki::queries::user::find_user_by_identity(caller.db(), label, &asked.external_id).await?;
    caller.describe(user).await
}

async fn find_connection(caller: Caller, asked: AboutBot) -> Result<Option<PluginConnection>> {
    let label = caller.plugin.label();
    let Some(assigned) = connections::find_bot_connection(caller.db(), asked.bot_id, label).await? else {
        return Ok(None);
    };

    let resolver = caller.scope.get::<dyn ConnectionResolver>().await?;
    let connection = unseal(resolver.resolve_assignment(label, &assigned.version()).await?);
    caller.plugin.describe_connection(caller.db(), connection).await.map(Some)
}

async fn list_connections(caller: Caller, _: Nothing) -> Result<Vec<PluginConnection>> {
    let seal = caller.scope.get::<SecretSeal>().await?;
    let mut found = Vec::new();

    for connection in connections::list_plugin_connections(caller.db(), caller.plugin.label()).await? {
        let held = PluginConnection {
            id: connection.id,
            name: connection.name,
            credential: serde_json::from_str(&seal.open(&connection.credential)?)?,
            settings: connection.settings.0,
            bot_settings: JsonObject::new(),
            bots: Vec::new(),
            others: Vec::new(),
            updated_at: Some(connection.updated_at),
            assigned_at: None,
        };
        found.push(caller.plugin.describe_connection(caller.db(), held).await?);
    }

    Ok(found)
}

async fn list_assignments(caller: Caller, _: Nothing) -> Result<Vec<ConnectionAssignment>> {
    let assigned = connections::list_plugin_assignments(caller.db(), caller.plugin.label()).await?;
    let assigned = assigned.into_iter().map(|assigned| ConnectionAssignment {
        binding: ConnectionVersion {
            bot_id: assigned.bot_id,
            connection_id: assigned.connection_id,
            id: assigned.id,
            updated_at: assigned.updated_at,
            connection_updated_at: assigned.connection_updated_at,
        },
        settings: assigned.connection_settings.0,
        bot_settings: assigned.settings.0,
    });
    Ok(assigned.collect())
}

async fn create_connection(caller: Caller, asked: NewConnection) -> Result<Option<Uuid>> {
    let label = caller.plugin.label();

    if !caller.grant.from_request || caller.plugin.definition.connection.is_none() {
        return Err(QuestionError::NotNow("create a connection").into());
    }

    let scope = caller.acting().await?;
    let service = scope.get::<dyn Connections>().await?;
    let creator = Some(asked.user_id);
    service.require_admin(creator).await?;
    let bot = caller.require_bot(asked.bot_id).await?;

    if connections::find_connection(caller.db(), label, &asked.name).await?.is_some()
        || connections::find_bot_connection(caller.db(), bot.id, label).await?.is_some()
    {
        return Ok(None);
    }

    let assignment = BotConnectionUpdate { connection: asked.name.clone(), settings: asked.bot_settings };
    let draft = ConnectionCreate {
        plugin: caller.plugin.definition.manifest.name.clone(),
        name: asked.name.clone(),
        credential: asked.credential,
        settings: asked.settings,
    };
    let created = async {
        service.create(draft, creator).await?;
        service.connect(&bot, label, assignment, creator).await
    };

    match created.await {
        Err(error) if error.status() == Some(StatusCode::CONFLICT) => {
            caller.db().rollback().await?;
            return Ok(None);
        }
        created => created?,
    };

    let created = connections::find_connection(caller.db(), label, &asked.name).await?;
    Ok(created.map(|created| created.id))
}

async fn get_event(caller: Caller, asked: AboutEvent) -> Result<Option<PluginOccurrence>> {
    caller.see(asked.event_id).await?.map(|event| describe(&event)).transpose()
}

async fn find_event(caller: Caller, asked: FindEvent) -> Result<Option<PluginOccurrence>> {
    let record = records::find_event_for_key(caller.db(), &asked.key).await?;
    let Some(record) = record.filter(|record| caller.plugin.definition.kind(&record.kind).is_some()) else {
        return Ok(None);
    };
    let event = caller.scope.events().log().parse(&record.kind, record.payload.0)?;
    describe(&event).map(Some)
}

async fn list_caused(caller: Caller, asked: ListCaused) -> Result<Vec<PluginOccurrence>> {
    let log = caller.scope.events().log();
    let mut found = Vec::new();

    for event_type in &asked.types {
        for record in records::list_caused_events(caller.db(), asked.causation_id, event_type).await? {
            let event = log.parse(&record.kind, record.payload.0)?;

            if caller.plugin.may_see(&event)? {
                found.push(describe(&event)?);
            }
        }
    }

    Ok(found)
}

async fn emit_events(caller: Caller, asked: EmitEvents) -> Result<()> {
    let malformed = |error: serde_json::Error| RequestError::Malformed(error.to_string());
    let events = asked.events.into_iter().map(serde_json::from_value::<PluginEvent>);
    let events = events.collect::<Result<_, _>>().map_err(malformed)?;
    let scope = caller.acting().await?;
    caller.plugin.record(scope.events(), events, About::default()).await
}

async fn ensure_subscription(caller: Caller, asked: EnsureSubscription) -> Result<()> {
    caller.require_own(&asked.subscription.event_type)?;
    let bot = caller.require_bot(asked.bot_id).await?;
    let scope = caller.acting().await?;
    let service = scope.get::<dyn Subscriptions>().await?;
    service.ensure(&bot, asked.subscription, &Author::system(caller.plugin.label())).await
}

async fn list_subscriptions(caller: Caller, asked: ListSubscriptions) -> Result<Vec<SubscriptionAnswer>> {
    let mut found = Vec::new();

    for event_type in &asked.event_types {
        caller.require_own(event_type)?;
        let active =
            subscriptions::list_active_subscriptions(caller.db(), event_type, utc_now(), None).await?;
        found.extend(active.into_iter().map(|subscription| SubscriptionAnswer {
            id: subscription.id,
            bot_id: subscription.bot_id,
            event_type: subscription.event_type,
            filter: subscription.filter.0,
            created_at: subscription.created_at,
        }));
    }

    Ok(found)
}

async fn find_last_turn(caller: Caller, asked: FindTurn) -> Result<Option<PluginOccurrence>> {
    if !asked.conversation_key.starts_with(&format!("{}:", caller.plugin.label())) {
        return Err(QuestionError::NotOwn(asked.conversation_key).into());
    }

    let history = caller.scope.get::<dyn TurnHistory>().await?;
    let turn = history.find_last_turn(asked.bot_id, &asked.conversation_key).await?;
    turn.map(|turn| describe(turn.occurrence())).transpose()
}

async fn tell_requester(caller: Caller, asked: TellRequester) -> Result<()> {
    let event = caller.see(asked.event_id).await?.ok_or(QuestionError::NoEvent)?;
    let scope = caller.acting().await?;
    scope.get::<dyn Notices>().await?.tell_requester(&event, &asked.text, &asked.topic).await
}

async fn seal(caller: Caller, asked: SealValue) -> Result<String> {
    caller.scope.get::<SecretSeal>().await?.seal(&asked.value)
}

async fn open(caller: Caller, asked: OpenValue) -> Result<String> {
    let opened = caller.scope.get::<SecretSeal>().await?.open(&asked.sealed);

    opened.map_err(|error| match error.find() {
        Some(SecretError::Unreadable) => QuestionError::Unreadable.into(),
        _ => error,
    })
}

async fn require_delivery(caller: Caller, asked: RequireDelivery) -> Result<JsonObject> {
    let tool = caller.plugin.definition.tool(&asked.tool);
    let tool = tool.ok_or_else(|| QuestionError::NotOwn(asked.tool.clone()))?;
    let check = DeliveryCheck {
        bot_id: asked.binding.bot_id,
        plugin: caller.plugin.label().to_owned(),
        binding: Some(asked.binding),
        permission: tool.permission.clone(),
        arguments: asked.arguments,
        requirements: ToolRequirements::default(),
    };
    caller.scope.get::<dyn Deliveries>().await?.require(check).await
}

async fn list_granted(caller: Caller, asked: AboutBot) -> Result<Vec<String>> {
    let control = controls::find_control(caller.db(), asked.bot_id).await?;
    let grants = control.map(|control| control.tool_grants.0).unwrap_or_default();
    let own = grants.into_iter().filter(|grant| *grant.plugin == *caller.plugin.label());
    Ok(own.map(|grant| grant.tool.to_string()).collect())
}

async fn decide_tools(caller: Caller, asked: DecideTools) -> Result<Vec<ToolDecision>> {
    let label = caller.plugin.label();
    let mut decisions = Vec::with_capacity(asked.permissions.len());

    for permission in asked.permissions {
        let permission: PluginPermission =
            serde_json::from_value(permission).map_err(|error| RequestError::Malformed(error.to_string()))?;
        let permission = read_permission(label, permission)?;
        let decision = governance::decide(caller.db(), asked.bot_id, label, &permission).await?;
        decisions.push(show_decision(decision));
    }

    Ok(decisions)
}

async fn draw_avatar(caller: Caller, asked: DrawAvatar) -> Result<String> {
    caller.db().commit().await?;
    Ok(BASE64_STANDARD.encode(avatars::render(&asked.avatar, asked.size).await?))
}

async fn read_file(caller: Caller, asked: ReadFile) -> Result<Bytes> {
    if !caller.grant.files.contains(&asked.file.id) {
        return Err(QuestionError::NotNow("read this file").into());
    }

    let content = caller.scope.get::<dyn MessageFiles>().await?.read(&asked.file).await?;
    caller.db().commit().await?;
    Ok(content)
}

async fn read_workspace(caller: Caller, asked: ReadWorkspace) -> Result<Bytes> {
    caller.workspace().await?.files.read(&asked.path, asked.limit).await
}

async fn write_workspace(request: Request) -> Response {
    let written = async {
        let (mut parts, body) = request.into_parts();
        let caller = Caller::identify(&mut parts).await?;
        let Query(WorkspacePath { path }) = Query::from_request_parts(&mut parts, &()).await?;
        let Workspace { files, keeps_existing } = caller.workspace().await?;
        let content = read_content(body).await?;

        if keeps_existing {
            KeepingExisting(&files).write(&path, content).await?;
        } else {
            files.write(&path, content).await?;
        }

        Ok(Json(()).into_response())
    };
    written.await.unwrap_or_else(refuse)
}

async fn read_content(body: Body) -> Result<Bytes> {
    read_body_within(body, WRITE_LIMIT, WRITE_DEADLINE).await
}
