pub mod desk;
pub mod sentry;
pub mod services;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::time::Duration;

use rcgen::{KeyPair, PKCS_RSA_SHA256};
use reqwest::{Client, Method, StatusCode};
use serde_json::{Value, json};
use tanuki::axum::Router;
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::queries::subscription as subscriptions;
use tanuki::schema::JsonObject;
use tanuki::schema::conversation::Conversation;
use tanuki::schema::workflow::WorkflowStepRun;
use tanuki::services::Identities;
use tanuki::settings::Settings;
use tanuki::tool::{Participants, ToolOutput, Toolset};
use tanuki_schedules::Schedules;
use tanuki_testing::{
    Database, Running, Shutdown, Tanuki, create_bot, scope, settings, tool_context, wait_for,
};
use tanuki_workflows::Workflows;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use desk::{Desk, EMAIL_HEADER};
use sentry::Change;
use services::Posted;

pub const ADMIN: &str = "admin@example.org";
pub const WORKFLOWS: &str = "/plugins/workflows/bots/clerk";

const HOST_TOKEN: &str = "a token that only the plugin host and Tanuki know";
const PLUGINS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plugins/integrations");
const PROGRAMS: [&str; 4] = ["github", "google_drive", "linear", "sentry"];
const PATIENCE: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(50);

pub struct Office {
    pub running: Running,
    pub bot: Bot,
    pub admin: User,
    pub posted: Posted,
    client: Client,
    address: String,
    servers: [JoinHandle<()>; 4],
    _database: Database,
    _bundled: TempDir,
}

impl Office {
    pub async fn open() -> Self {
        let (database, posted) = (Database::create().await, Posted::default());
        let (outside, services) = serve(services::router(posted.clone())).await;
        let hosted = Router::new()
            .nest("/github", tanuki_plugin::router(services::github(&outside)))
            .nest("/google_drive", tanuki_plugin::router(services::google_drive(&outside)))
            .nest("/linear", tanuki_plugin::router(services::linear(&outside)))
            .nest("/sentry", tanuki_plugin::router(sentry::plugin()));
        let (host, plugins) = serve(hosted).await;
        let bundled = bundle();
        let (questions, listener) = bind().await;
        let assemble = || {
            let settings = Settings {
                admin_emails: vec![ADMIN.to_owned()],
                plugins: PROGRAMS.map(str::to_owned).to_vec(),
                bundled_plugins: Some(bundled.path().to_owned()),
                plugin_host_url: Some(host.parse().unwrap()),
                plugin_api_url: Some(questions.parse().unwrap()),
                plugin_host_token: Some(HOST_TOKEN.to_owned().into()),
                secret_key: Some(Uuid::now_v7().to_string().into()),
                ..settings(&database.url)
            };
            Tanuki::new(settings).unwrap().plugin(Schedules).plugin(Workflows::default()).plugin(Desk)
        };
        assemble().migrate().await.unwrap();
        let running = assemble().start().await.unwrap();
        let answers = tokio::spawn(answer(listener, running.questions.clone()));
        let (address, tanuki) = serve(running.router.clone()).await;

        let office = Self {
            bot: create_bot(&running, "clerk", ADMIN).await,
            admin: find_admin(&running).await,
            running,
            posted,
            client: Client::new(),
            address,
            servers: [services, plugins, answers, tanuki],
            _database: database,
            _bundled: bundled,
        };
        office.connect().await;
        office
    }

    async fn connect(&self) {
        let key = KeyPair::generate_for(&PKCS_RSA_SHA256).unwrap().serialize_pem();
        let google =
            json!({ "client_email": "bot@example.org", "private_key_id": "abcd", "private_key": key });

        for (plugin, credential, settings, assigned) in [
            (
                "github",
                json!({ "app_id": 1, "private_key": key }),
                json!({ "owner": "acme", "bot_id": self.bot.id }),
                json!({ "repositories": ["tools"] }),
            ),
            ("google_drive", google, json!({ "read_only": false }), json!({ "drives": ["shared"] })),
            (
                "linear",
                json!({ "client_secret": "fake" }),
                json!({ "client_id": "acme", "read_only": false }),
                json!({ "teams": ["ENG"] }),
            ),
            (
                "sentry",
                json!({ "token": "fake" }),
                json!({ "organization": "acme" }),
                json!({ "projects": ["api"] }),
            ),
        ] {
            let connection =
                json!({ "plugin": plugin, "name": "main", "credential": credential, "settings": settings });
            self.send(Method::POST, "/connections", connection).await.expect(StatusCode::CREATED);

            let assignment = json!({ "connection": "main", "settings": assigned });
            let path = format!("/bots/clerk/connections/{plugin}");
            self.send(Method::PUT, &path, assignment).await.expect(StatusCode::OK);
        }

        for tool in ["github_add_issue_comment", "comment_on_linear_issue", "create_google_doc"] {
            let (path, allow) = (format!("/bots/clerk/permissions/{tool}"), json!({ "decision": "allow" }));
            self.send(Method::PUT, &path, allow).await.expect(StatusCode::NO_CONTENT);
        }
    }

    pub async fn send(&self, method: Method, path: &str, body: Value) -> Answer {
        let request = self.client.request(method, format!("{}{path}", self.address));
        let response = request.header(EMAIL_HEADER, ADMIN).json(&body).send().await.unwrap();
        Answer { status: response.status(), text: response.text().await.unwrap() }
    }

    pub async fn regress(&self, change: Change, signature: &str) -> StatusCode {
        let request = self
            .client
            .post(format!("{}/events/sentry", self.address))
            .header("Sentry-Hook-Resource", "issue")
            .header("Sentry-Hook-Signature", signature)
            .body(change.body());
        request.send().await.unwrap().status()
    }

    pub async fn get(&self, path: &str) -> Value {
        self.send(Method::GET, path, Value::Null).await.expect(StatusCode::OK)
    }

    pub async fn save(&self, workflow: Value) -> Uuid {
        let saved = self.send(Method::POST, WORKFLOWS, workflow).await.expect(StatusCode::CREATED);
        saved["subscription"]["id"].as_str().unwrap().parse().unwrap()
    }

    pub async fn run_now(&self, workflow_id: Uuid) -> Uuid {
        let path = format!("/plugins/schedules/bots/clerk/{workflow_id}/runs");
        let run = self.send(Method::POST, &path, Value::Null).await.expect(StatusCode::ACCEPTED);
        run["event_id"].as_str().unwrap().parse().unwrap()
    }

    pub async fn outcome<E: Event>(&self, workflow_id: Uuid, run_id: Uuid, step_id: &str) -> On<E> {
        let step = WorkflowStepRun { workflow_id, run_id, step_id: step_id.parse().unwrap() };
        wait_for(&self.running, &step.key(E::NAME)).await.on().unwrap()
    }

    pub async fn give_home(&self, workflow_id: Uuid) {
        let home = Conversation {
            bot_id: self.bot.id,
            plugin: "chat".to_owned(),
            event_type: "chat.message.received".to_owned(),
            payload: JsonObject::new(),
        };
        let scope = scope(&self.running);
        subscriptions::update_subscription_home(scope.db(), workflow_id, &home).await.unwrap();
        scope.db().commit().await.unwrap();
    }

    pub async fn told(&self, workflow_id: Uuid) -> String {
        let key = format!("{}:failed:{workflow_id}:{}", BotNoticeRequested::NAME, utc_now().date_naive());
        let notice = wait_for(&self.running, &key).await;
        notice.on::<BotNoticeRequested>().unwrap().text.clone()
    }

    pub async fn next_notification(&self) -> String {
        let found = tokio::time::timeout(PATIENCE, async {
            loop {
                if let Some(text) = self.get("/plugins/workflows/notifications").await[0]["text"].as_str() {
                    return text.to_owned();
                }

                tokio::time::sleep(PAUSE).await;
            }
        });
        found.await.expect("no notification arrived")
    }

    pub async fn call(&self, asking: Asking<'_>, tool: &str, arguments: Value) -> Result<Value> {
        let scope = scope(&self.running);
        let context = ToolContext {
            initiator_user_id: Some(self.admin.id),
            participants: Participants::new(Some(self.admin.id)),
            origin: asking.origin.cloned(),
            ..tool_context(&scope, asking.bot, "private")
        };
        let plugin = self.running.context.registry.find("workflows").unwrap();
        let turn = plugin.turn(&scope, &context).await?;
        let offers = |toolset: &&Arc<dyn Toolset>| toolset.specs().iter().any(|spec| spec.name == tool);
        let toolset = turn.tools.iter().find(offers).unwrap_or_else(|| panic!("{tool} isn't offered"));

        let ToolOutput::Text(output) = toolset.call(&context, tool, arguments).await? else {
            panic!("{tool} answered with an image");
        };
        scope.db().commit().await?;
        Ok(serde_json::from_str(&output)?)
    }

    pub async fn listeners(&self, event: impl Emit) -> usize {
        let scope = scope(&self.running);
        let plugin = self.running.context.registry.find("workflows").unwrap();
        let hooks = plugin.hook_source().unwrap().matching(scope.db(), &event.into_occurrence()).await;
        hooks.unwrap().len()
    }

    pub async fn close(self) {
        self.running.stop(Shutdown::Drained).await;
        self.servers.iter().for_each(JoinHandle::abort);
    }
}

pub struct Asking<'a> {
    pub bot: &'a Bot,
    pub origin: Option<&'a Occurrence>,
}

pub struct Answer {
    pub status: StatusCode,
    pub text: String,
}

impl Answer {
    pub fn expect(self, status: StatusCode) -> Value {
        assert_eq!(self.status, status, "{}", self.text);
        serde_json::from_str(&self.text).unwrap_or_default()
    }
}

fn bundle() -> TempDir {
    let (bundled, plugins) = (TempDir::new().unwrap(), Path::new(PLUGINS));

    for name in PROGRAMS.into_iter().filter(|name| *name != "sentry") {
        symlink(plugins.join(name), bundled.path().join(name)).unwrap();
    }

    let manifest = fs::read_to_string(plugins.join("sentry/plugin.json")).unwrap();
    let mut manifest: Value = serde_json::from_str(&manifest).unwrap();

    for event in manifest["events"].as_array_mut().unwrap() {
        event.as_object_mut().unwrap().remove("needs");
    }

    let sentry = bundled.path().join("sentry");
    fs::create_dir(&sentry).unwrap();
    fs::write(sentry.join("plugin.json"), manifest.to_string()).unwrap();
    bundled
}

async fn bind() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    (format!("http://{}", listener.local_addr().unwrap()), listener)
}

async fn answer(listener: TcpListener, router: Router) {
    tanuki::axum::serve(listener, router).await.unwrap();
}

async fn serve(router: Router) -> (String, JoinHandle<()>) {
    let (address, listener) = bind().await;
    (address, tokio::spawn(answer(listener, router)))
}

async fn find_admin(running: &Running) -> User {
    let scope = scope(running);
    let admin = scope.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap();
    scope.db().commit().await.unwrap();
    admin
}
