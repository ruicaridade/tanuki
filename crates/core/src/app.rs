use std::future::pending;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::Request;
use axum::middleware::{Next, from_fn, from_fn_with_state, map_response};
use axum::response::Response;
use dbos::{Client, ClientConfig};
use include_dir::{Dir, include_dir};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tanuki::Result;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::event::{Event, EventLog};
use tanuki::events::TanukiStarted;
use tanuki::hooks::Schedule;
use tanuki::http::CoreRoutes;
use tanuki::plugin::{ModelOffer, Plugin, PluginRegistry, Starting, linked, load};
use tanuki::quota::PersonQuota;
use tanuki::schema::mcp::McpDeployment;
use tanuki::scope::{Container, Scope};
use tanuki::services::Models;
use tanuki::settings::Settings;
use tanuki::skills::{GlobalSkills, SkillDirectory};
use tanuki::tracing::{error, info};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinSet;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::normalize_path::NormalizePath;
use tower_http::timeout::RequestBodyTimeoutLayer;
use uuid::Uuid;

use crate::additions::{Additions, Chosen, Fixed};
use crate::engine::store::unexpected;
use crate::engine::{APPLICATION, Capacity, CronScheduler, EventStore, Execution, HookRegistry, Shutdown};
use crate::folder::Folder;
use crate::hosted::{Access, Catalog, Listeners};
use crate::mcp::McpIntegration;
use crate::restart::{Restart, replace_process};
use crate::services::SystemService;
use crate::telemetry::{Telemetry, answer_panic, log_access};
use crate::templates::Templates;
use crate::{edge, hooks, hosted, migrations, routers, server};

const BODY_LIMIT: usize = 1024 * 1024;
const BODY_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_CONNECTIONS: NonZeroU32 = NonZeroU32::new(64).expect("64 is not zero");
const SPARE_CONNECTIONS: u32 = 10;

static SKILLS: Dir = include_dir!("$CARGO_MANIFEST_DIR/skills");

struct Prepared {
    settings: Settings,
    plugins: Vec<Arc<dyn Plugin>>,
    skills: Vec<SkillDirectory>,
    templates: Templates,
    mcp_servers: Vec<McpDeployment>,
    catalog: Arc<Catalog>,
}

struct Assembled {
    settings: Settings,
    registry: PluginRegistry,
    skills: GlobalSkills,
    templates: Templates,
}

impl Prepared {
    fn fixed(&self) -> Fixed {
        Fixed {
            plugins: self.plugins.iter().map(|plugin| plugin.name().to_owned()).collect(),
            mcp_servers: self.mcp_servers.clone(),
        }
    }

    async fn assemble(&self, added: Vec<Arc<dyn Plugin>>) -> Result<Assembled> {
        let registry = PluginRegistry::new(self.plugins.iter().cloned().chain(added).collect())?;
        let skills = GlobalSkills::load(&self.skills, registry.plugins()).await?;
        let templates = self.templates.clone().without_skills(&skills.names);
        Ok(Assembled { settings: self.settings.clone(), registry, skills, templates })
    }
}

pub struct Tanuki {
    settings: Settings,
    named: Vec<String>,
    plugins: Vec<Arc<dyn Plugin>>,
    skills: Vec<SkillDirectory>,
}

impl Tanuki {
    pub fn new(settings: Settings) -> Result<Self> {
        let more = settings.more_plugins.iter().filter(|name| !settings.plugins.contains(name));
        let names = settings.plugins.iter().chain(more).cloned();
        let (loaded, named): (Vec<_>, Vec<_>) = names.partition(|name| linked().contains(&**name));
        let plugins = loaded.iter().map(|name| load(name)).collect::<Result<_>>()?;
        Ok(Self { settings, named, plugins, skills: vec![SkillDirectory::embedded(&SKILLS)] })
    }

    pub fn from_env() -> Result<Self> {
        Self::new(Settings::load()?)
    }

    pub fn plugin(mut self, plugin: impl Plugin) -> Self {
        self.plugins.push(Arc::new(plugin));
        self
    }

    pub fn skills(mut self, folder: impl Into<PathBuf>) -> Self {
        self.skills.push(SkillDirectory::folder(folder));
        self
    }

    pub async fn check(self) -> Result {
        self.prepare().await?.assemble(Vec::new()).await.map(|_| ())
    }

    pub async fn migrate(self) -> Result {
        let prepared = self.prepare().await?;
        let mut plugins = prepared.assemble(Vec::new()).await?.registry.plugins().to_vec();

        for name in linked() {
            if plugins.iter().any(|plugin| plugin.name() == name) {
                continue;
            }

            match load(name) {
                Ok(found) => plugins.push(found),
                Err(error) => {
                    info!(plugin = name, %error, "left out the migrations of a plugin that can't run")
                }
            }
        }

        migrations::migrate(&connect(&prepared.settings).await?, &plugins, &prepared.catalog).await
    }

    async fn prepare(self) -> Result<Prepared> {
        let Self { settings, named, mut plugins, mut skills } = self;
        let catalog = Arc::new(Catalog::read(&settings).await?);
        let mut templates = Templates::bundled().await?;
        let mut mcp_servers = settings.mcp_servers.clone();

        if let Some(root) = &settings.folder {
            let folder = Folder::read(root).await?;
            skills.extend(folder.skills);
            templates.extend(folder.templates);
            mcp_servers.extend(folder.mcp_servers);
        }

        for name in &named {
            plugins.push(catalog.load(name)?);
        }

        for deployment in &mcp_servers {
            plugins.push(Arc::new(McpIntegration::new(deployment.clone())));
        }

        Ok(Prepared { settings, plugins, skills, templates, mcp_servers, catalog })
    }

    pub async fn run(mut self) -> Result {
        let version = self.settings.version.get_or_insert_with(development_version).clone();
        let telemetry = Telemetry::start(&version)?;
        let served = self.serve().await;
        telemetry.stop().await;

        match served? {
            Shutdown::Restarting => replace_process(),
            Shutdown::Drained | Shutdown::Interrupted => Ok(()),
        }
    }

    async fn serve(self) -> Result<Shutdown> {
        let mut running = self.start().await?;
        let context = running.context.clone();
        let settings = &context.settings;
        let listener = TcpListener::bind((settings.host.as_str(), settings.port)).await?;
        info!(address = %listener.local_addr()?, version = running.context.version, "tanuki listening");

        let (stop, mut stopped) = watch::channel(false);
        let mut serving = JoinSet::new();
        let stopping = async move {
            let _ = stopped.wait_for(|stopped| *stopped).await;
        };

        if let Some(port) = settings.health_port {
            let listener = TcpListener::bind((settings.host.as_str(), port)).await?;
            let probes = probes(&running.context);
            serving.spawn(server::serve(listener, probes, PROBE_CONNECTIONS, pending()));
        }

        if running.context.container.find::<Access>().is_some() {
            let listener = TcpListener::bind(settings.plugin_api_address).await?;
            let questions = running.questions.clone();
            serving.spawn(server::serve(listener, questions, settings.connection_limit, pending()));
        }

        let router = running.router.clone();
        serving.spawn(server::serve(listener, router, settings.connection_limit, stopping));
        running.listen();

        let restart = running.context.container.find::<Restart>().expect("Core supplies it");
        let shutdown = Shutdown::requested(&running.context.registry, &restart).await?;
        let _ = stop.send(true);
        running.stop(shutdown).await;
        serving.abort_all();
        Ok(shutdown)
    }

    pub async fn start(self) -> Result<Running> {
        let prepared = self.prepare().await?;
        let pool = connect(&prepared.settings).await?;
        migrations::migrate_engine(&pool).await?;

        let db = Db::new(pool.clone());
        migrations::check_applied(&db, &prepared.plugins).await?;
        let fixed = prepared.fixed();
        let chosen = Chosen::read(&db, &fixed).await?;
        db.commit().await?;

        let (added, mut problems) = chosen.load(&prepared.catalog);

        if !added.is_empty() {
            let additions = Additions {
                fixed,
                chosen: chosen.clone(),
                problems: problems.clone(),
                catalog: prepared.catalog.clone(),
            };

            match launch(&prepared, added, additions, pool.clone()).await {
                Ok(running) => return Ok(running),
                Err(error) => {
                    error!(?error, "starting without the plugins and MCP servers added in the app");
                    problems
                        .push(format!("Tanuki runs without the plugins and MCP servers added here: {error}"));
                }
            }
        }

        let additions =
            Additions { fixed: prepared.fixed(), chosen, problems, catalog: prepared.catalog.clone() };
        launch(&prepared, Vec::new(), additions, pool).await
    }
}

async fn launch(
    prepared: &Prepared,
    added: Vec<Arc<dyn Plugin>>,
    additions: Additions,
    pool: PgPool,
) -> Result<Running> {
    let Assembled { settings, registry, skills, templates } = prepared.assemble(added).await?;
    let registry = Arc::new(registry);
    let client = Client::connect(ClientConfig {
        app_name: Some(APPLICATION.to_owned()),
        ..ClientConfig::new(&settings.database_url)
    })
    .await
    .map_err(unexpected)?;
    let hooks = Arc::new(HookRegistry::new(hooks::owners(), hooks::sources(&registry), registry.clone())?);
    let store = Arc::new(EventStore::new(registry.clone(), hooks.clone(), client.clone()));
    let container = Arc::new(Container::new(pool, store.clone())?);

    let context = Arc::new(Context {
        version: settings.version.clone().unwrap_or_else(development_version),
        skills,
        scheduler: Arc::new(CronScheduler::new(client.clone())),
        settings,
        registry,
        container: container.clone(),
    });
    container.supply(context.clone());
    container.supply(Arc::new(PersonQuota::new(&context.settings)));
    container.supply(Arc::new(SystemService::new(&context.settings)?));
    container.supply(Arc::new(templates));

    if let Some(access) = prepared.catalog.access() {
        container.supply(access.clone());
    }

    container.supply(Arc::new(additions));
    container.supply(Arc::new(Restart::default()));
    container.supply(hooks.clone());
    container.supply(store.clone());
    container.supply(Arc::new(client.clone()));

    let mut starting = Starting::new(context.clone());

    match execute(&context, hooks, &mut starting).await {
        Ok(execution) => Ok(Running {
            router: router(&context),
            questions: questions(&context),
            listeners: None,
            context,
            store,
            client,
            execution,
            starting,
        }),
        Err(error) => {
            starting.stop().await;
            client.close().await;
            Err(error)
        }
    }
}

async fn execute(
    context: &Arc<Context>,
    hooks: Arc<HookRegistry>,
    starting: &mut Starting,
) -> Result<Arc<Execution>> {
    let scope = Scope::open(context.container.clone(), None);
    migrations::check_applied(scope.db(), context.registry.plugins()).await?;

    for plugin in context.registry.plugins() {
        plugin.start(starting).await?;
    }

    hooks.check(&context.container)?;
    context.scheduler.reconcile(&schedules(context).await?, None).await?;
    let execution = Execution::start(context.clone(), hooks).await?;

    if let Err(error) = announce(context).await {
        execution.stop(Shutdown::Interrupted.patience()).await;
        return Err(error);
    }

    Ok(execution)
}

async fn announce(context: &Context) -> Result {
    let scope = Scope::open(context.container.clone(), None);
    let announcement = TanukiStarted { version: context.version.clone() }.keyed(format!(
        "{}:{}",
        TanukiStarted::NAME,
        context.version
    ));

    offer_own_models(&scope, context).await?;
    scope.events().emit(announcement).await?;
    scope.db().commit().await
}

pub struct Running {
    pub context: Arc<Context>,
    pub router: Router,
    pub questions: Router,
    pub store: Arc<EventStore>,
    client: Client,
    execution: Arc<Execution>,
    listeners: Option<Listeners>,
    starting: Starting,
}

impl Running {
    pub fn log(&self) -> &Arc<dyn EventLog> {
        self.context.container.log()
    }

    pub fn listen(&mut self) {
        self.listeners.get_or_insert_with(|| Listeners::start(&self.context));
    }

    pub async fn stop(self, shutdown: Shutdown) {
        if let Some(listeners) = self.listeners {
            listeners.stop().await;
        }

        self.execution.stop(shutdown.patience()).await;
        self.starting.stop().await;
        self.client.close().await;
        self.context.pool().close().await;
        info!(version = self.context.version, "tanuki stopped");
    }
}

fn development_version() -> String {
    format!("dev-{}", Uuid::now_v7().simple())
}

async fn connect(settings: &Settings) -> Result<PgPool> {
    let queues = u32::try_from(Capacity::QUEUES.len()).expect("there are three queues");
    let connections = queues * settings.execution_concurrency + SPARE_CONNECTIONS;
    Ok(PgPoolOptions::new().max_connections(connections).connect(&settings.database_url).await?)
}

async fn schedules(context: &Context) -> Result<Vec<Schedule>> {
    let scope = Scope::open(context.container.clone(), None);
    let mut found = hooks::schedules();

    for plugin in context.registry.plugins() {
        found.extend(plugin.schedules());
        found.extend(plugin.load_schedules(scope.db()).await?);
    }

    Ok(found)
}

async fn offer_own_models(scope: &Scope, context: &Context) -> Result {
    let models = scope.get::<dyn Models>().await?;

    for plugin in context.registry.plugins() {
        let Some(runtime) = plugin.runtime().filter(|runtime| runtime.worker_tokens().is_empty()) else {
            continue;
        };
        let offer = ModelOffer {
            runtime: plugin.name().to_owned(),
            pool: String::new(),
            models: runtime.models(),
            unlisted: false,
        };
        models.offer(offer).await?;
    }

    Ok(())
}

fn router(context: &Arc<Context>) -> Router {
    let mut routes = routers::router();

    for plugin in context.registry.plugins() {
        let hosted = plugin.router_host().map(|host| host.collect_routes(context.registry.plugins()));
        let offered = plugin.routes().merge(hosted.unwrap_or_default());
        routes = routes.nest(&format!("/plugins/{}", plugin.name()), offered);
    }

    context.container.supply(Arc::new(CoreRoutes(routes.clone())));
    let router = routes.layer(from_fn_with_state(context.container.clone(), open_scope));
    let router = Router::new()
        .fallback_service(NormalizePath::trim_trailing_slash(router))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(RequestBodyTimeoutLayer::new(BODY_TIMEOUT));

    edge::limit_addresses(router, &context.settings)
        .layer(CatchPanicLayer::custom(answer_panic))
        .layer(map_response(edge::protect))
        .layer(from_fn(log_access))
}

fn probes(context: &Arc<Context>) -> Router {
    routers::probes().layer(from_fn_with_state(context.container.clone(), open_scope))
}

fn questions(context: &Arc<Context>) -> Router {
    hosted::router()
        .layer(from_fn_with_state(context.container.clone(), open_scope))
        .layer(CatchPanicLayer::custom(answer_panic))
        .layer(from_fn(log_access))
}

async fn open_scope(
    State(container): State<Arc<Container>>,
    mut request: Request<Body>,
    next: Next,
) -> Response {
    request.extensions_mut().insert(Scope::open(container, None));
    next.run(request).await
}
