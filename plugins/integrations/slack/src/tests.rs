use std::collections::HashMap;
use std::sync::Mutex;

use axum::{Router, serve};
use sqlx::{query, query_scalar};
use tanuki::http::Uri;
use tanuki::queries::user as users;
use tanuki::secrets::SecretSeal;
use tanuki::services::Identities;
use tanuki_testing::rehearsal::{ADMIN, Rehearsal, SECRET_KEY, echo};
use tanuki_testing::{emit, scope};
use tokio::net::TcpListener;
use url::Url;

use super::*;
use crate::members::Members;
use crate::models::App;
use crate::schema::SlackAppStatus;

const TEAM: &str = "T1";
const APP: &str = "A1";
const PERSON: &str = "U1";
const DELETE: &str = "apps.manifest.delete";
const LOOKUP: &str = "users.info";
const EXCHANGE: &str = "oauth.v2.access";

#[derive(Default)]
struct FakeSlack {
    answers: Mutex<HashMap<String, (StatusCode, serde_json::Value)>>,
    calls: Mutex<Vec<String>>,
}

impl FakeSlack {
    async fn open() -> (Arc<Self>, SlackApi) {
        let slack = Arc::new(Self::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answering = slack.clone();
        let router = Router::new().fallback(async move |uri: Uri| {
            let method = uri.path().trim_start_matches('/').to_owned();
            answering.calls.lock().unwrap().push(method.clone());

            let known = answering.answers.lock().unwrap().get(&method).cloned();
            let (status, body) = known.unwrap_or((StatusCode::OK, json!({ "ok": true })));
            (status, axum::Json(body))
        });
        tokio::spawn(async move { serve(listener, router).await.unwrap() });

        (slack, SlackApi::reach(&address).unwrap())
    }

    fn answer(&self, method: &str, body: serde_json::Value) {
        self.answers.lock().unwrap().insert(method.to_owned(), (StatusCode::OK, body));
    }

    fn refuse(&self, method: &str, code: &str) {
        self.answer(method, json!({ "ok": false, "error": code }));
    }

    fn go_down(&self, method: &str) {
        let answer = (StatusCode::BAD_GATEWAY, json!({}));
        self.answers.lock().unwrap().insert(method.to_owned(), answer);
    }

    fn count(&self, method: &str) -> usize {
        self.calls.lock().unwrap().iter().filter(|call| *call == method).count()
    }
}

struct Office {
    slack: Arc<FakeSlack>,
    rehearsal: Rehearsal,
    bot: Bot,
}

impl Office {
    async fn open() -> Self {
        let configure = |settings: &mut tanuki::settings::Settings| {
            settings.public_url = Some("https://tanuki.example.org".parse().unwrap());
        };
        let rehearsal =
            Rehearsal::configured(configure, |turn| echo(&turn.text), |tanuki| tanuki.plugin(Slack)).await;
        let (slack, api) = FakeSlack::open().await;
        rehearsal.running.context.container.supply(Arc::new(api));

        let bot = rehearsal.add_bot("scout").await;
        rehearsal.settle().await;

        let scope = scope(&rehearsal.running);
        let sealed = SecretSeal::new(Some(&SECRET_KEY.into())).seal("secret").unwrap();
        query(
            "INSERT INTO slack_workspaces (id, team_id, user_id, refresh_token_sealed, access_token_sealed,
                access_expires_at, created_at, updated_at)
            VALUES ($1, $2, 'U0', $3, $3, now() + interval '1 day', now(), now())",
        )
        .bind(bot.id)
        .bind(TEAM)
        .bind(&sealed)
        .execute(scope.db())
        .await
        .unwrap();
        query(
            "INSERT INTO slack_apps (id, bot_id, workspace_id, status, app_id, client_id, client_secret_sealed,
                signing_secret_sealed, bot_token_sealed, bot_user_id, created_at, updated_at)
            VALUES ($1, $1, $1, 'INSTALLED', $2, 'client', $3, $3, $3, 'UB', now(), now())",
        )
        .bind(bot.id)
        .bind(APP)
        .bind(&sealed)
        .execute(scope.db())
        .await
        .unwrap();
        scope.db().commit().await.unwrap();

        Self { slack, rehearsal, bot }
    }

    fn scope(&self) -> Scope {
        scope(&self.rehearsal.running)
    }

    async fn app(&self) -> Option<App> {
        queries::find_app(self.scope().db(), self.bot.id).await.unwrap()
    }

    async fn removing(&self) -> Option<bool> {
        queries::find_workspace(self.scope().db(), TEAM).await.unwrap().map(|workspace| workspace.removing)
    }

    async fn remove_workspace(&self) -> Vec<Occurrence> {
        let request = SlackWorkspaceRemovalRequested { team_id: TEAM.to_owned() };
        emit(&self.rehearsal.running, request).await;
        self.rehearsal.settle().await
    }

    async fn confirmed(&self) -> Result<bool> {
        let scope = self.scope();
        let confirmed = scope.get::<Members>().await?.is_confirmed(TEAM, PERSON).await;
        scope.db().commit().await?;
        confirmed
    }

    async fn outlive_check(&self) {
        let scope = self.scope();
        query("UPDATE slack_members SET recheck_at = now()").execute(scope.db()).await.unwrap();
        scope.db().commit().await.unwrap();
    }
}

fn person(deleted: bool) -> serde_json::Value {
    let profile = json!({ "email": ADMIN });
    json!({ "ok": true, "user": { "team_id": TEAM, "deleted": deleted, "profile": profile } })
}

fn assert_locked_out(app: &App) {
    assert_eq!(app.status, SlackAppStatus::AwaitingDeletion);
    assert_eq!(app.app_id.as_deref(), Some(APP));
    assert_eq!((&app.bot_token_sealed, &app.signing_secret_sealed), (&None, &None));
    assert_eq!(app.client_secret_sealed, None);
}

#[tokio::test]
async fn a_workspace_leaves_once_slack_has_deleted_its_apps() {
    let office = Office::open().await;
    office.slack.refuse(DELETE, "not_allowed");

    let events = office.remove_workspace().await;
    let failed = events.iter().find_map(Occurrence::on::<SlackAppDeletionFailed>).unwrap();
    assert_eq!((&*failed.app_id, &*failed.reason), (APP, "not_allowed"));
    assert_locked_out(&office.app().await.unwrap());
    assert_eq!(office.removing().await, Some(true));

    office.slack.answer(DELETE, json!({ "ok": true }));
    let events = office.remove_workspace().await;
    assert!(events.iter().any(|event| event.is::<SlackAppDeleted>()));
    assert!(events.iter().any(|event| event.is::<SlackWorkspaceRemoved>()));
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, None);

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn no_bot_joins_a_workspace_that_is_being_removed() {
    let office = Office::open().await;
    let bot = office.rehearsal.add_bot("latecomer").await;
    office.rehearsal.settle().await;

    let removing = office.scope();
    queries::update_workspace_removing(removing.db(), office.bot.id).await.unwrap();

    let joining = office.scope();
    let apps = joining.get::<Apps>().await.unwrap();
    let connected = async { apps.connect(&bot, TEAM, None).await };
    let removed = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        removing.db().commit().await.unwrap();
    };
    let (connected, ()) = tokio::join!(connected, removed);
    assert!(connected.is_err());

    joining.db().rollback().await.unwrap();
    office.rehearsal.stop().await;
}

#[tokio::test]
async fn a_deletion_is_repeated_while_slack_is_down() {
    let office = Office::open().await;
    let request = office.app().await.unwrap().deletion();
    let scope = office.scope();
    let apps = scope.get::<Apps>().await.unwrap();
    let count = async |name: &str| {
        let find = "SELECT count(*) FROM events WHERE type = $1";
        query_scalar::<_, i64>(find).bind(name).fetch_one(scope.db()).await.unwrap()
    };
    let attempt = async |repeats| {
        let request = SlackAppDeletionRequested { repeats, ..request.clone() };
        apps.delete_requested(&request).await.unwrap();
        (count(SlackAppDeletionRequested::NAME).await, count(SlackAppDeletionFailed::NAME).await)
    };

    office.slack.go_down(DELETE);
    assert_eq!(attempt(0).await, (1, 0));
    assert_locked_out(&queries::get_app(scope.db(), office.bot.id).await.unwrap());
    assert_eq!(attempt(4).await, (1, 1));

    office.slack.answer(DELETE, json!({ "ok": true }));
    assert_eq!(attempt(1).await, (1, 1));
    assert!(queries::find_app(scope.db(), office.bot.id).await.unwrap().is_none());
    assert!(queries::find_workspace(scope.db(), TEAM).await.unwrap().is_some());

    scope.db().rollback().await.unwrap();
    office.rehearsal.stop().await;
}

#[tokio::test]
async fn an_admin_can_forget_only_what_awaits_deletion() {
    let office = Office::open().await;
    let admin = {
        let scope = office.scope();
        scope.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap()
    };
    let forget = async |whole: bool| {
        let scope = office.scope();
        let apps = scope.get::<Apps>().await.unwrap();
        let forgotten = match whole {
            true => apps.forget_workspace(TEAM, admin.id).await,
            false => apps.forget_app(TEAM, APP, admin.id).await,
        };
        let status = forgotten.map_err(|error| error.status());
        scope.db().commit().await.unwrap();
        status
    };
    assert_eq!(forget(false).await, Err(Some(StatusCode::NOT_FOUND)));
    assert_eq!(forget(true).await, Err(Some(StatusCode::CONFLICT)));

    office.slack.refuse(DELETE, "not_allowed");
    emit(&office.rehearsal.running, BotDeleted { bot_id: office.bot.id, name: "scout".to_owned() }).await;
    office.rehearsal.settle().await;
    assert_locked_out(&office.app().await.unwrap());
    assert_eq!(office.removing().await, Some(false));

    assert_eq!(forget(false).await, Ok(()));
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, Some(false));
    assert_eq!(office.slack.count(DELETE), 1);

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn forgetting_a_workspace_forgets_the_apps_slack_kept() {
    let office = Office::open().await;
    office.slack.refuse(DELETE, "not_allowed");
    office.remove_workspace().await;

    let scope = office.scope();
    let admin = scope.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap();
    scope.get::<Apps>().await.unwrap().forget_workspace(TEAM, admin.id).await.unwrap();
    scope.db().commit().await.unwrap();

    let events = office.rehearsal.settle().await;
    let forgotten = events.iter().find_map(Occurrence::on::<SlackAppForgotten>).unwrap();
    assert_eq!((forgotten.app_id.as_deref(), forgotten.forgotten_by), (Some(APP), admin.id));
    assert!(events.iter().any(|event| event.is::<SlackWorkspaceRemoved>()));
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, None);

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn a_person_is_checked_again_once_the_last_check_is_old() {
    let office = Office::open().await;
    office.slack.go_down(LOOKUP);
    assert!(office.confirmed().await.is_err());

    office.slack.answer(LOOKUP, person(false));
    assert!(office.confirmed().await.unwrap());
    office.slack.answer(LOOKUP, person(true));
    assert!(office.confirmed().await.unwrap());
    assert_eq!(office.slack.count(LOOKUP), 2);

    office.outlive_check().await;
    office.slack.go_down(LOOKUP);
    assert!(office.confirmed().await.unwrap());

    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(true));
    assert!(!office.confirmed().await.unwrap());

    office.outlive_check().await;
    office.slack.go_down(LOOKUP);
    assert!(!office.confirmed().await.unwrap());

    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(false));
    assert!(office.confirmed().await.unwrap());

    office.outlive_check().await;
    office.slack.refuse(LOOKUP, "user_not_found");
    assert!(!office.confirmed().await.unwrap());

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn a_linked_person_who_left_slack_starts_turns_as_nobody() {
    let office = Office::open().await;
    office.slack.answer(LOOKUP, person(false));

    let scope = office.scope();
    let conversations = scope.get::<Conversations>().await.unwrap();
    let message: SlackMessageReceived = serde_json::from_value(json!({
        "team_id": TEAM, "channel_id": "C1", "channel_type": "channel", "ts": "1700000000.000100",
        "thread_ts": null, "user_id": PERSON, "author_is_bot": false, "posted_by_bot_id": null,
        "direct_to_user_id": null, "mentioned_user_ids": [], "is_thread_reply": false, "text": "Hello",
    }))
    .unwrap();

    let identity = conversations.find_initiator(&message).await.unwrap().unwrap().identity.unwrap();
    let user = scope.get::<dyn Identities>().await.unwrap().resolve(&identity).await.unwrap();
    let linked = users::find_user_by_identity(scope.db(), NAME, &format!("{TEAM}:{PERSON}")).await.unwrap();
    assert_eq!(linked.map(|user| user.id), Some(user.id));

    let initiator = conversations.find_initiator(&message).await.unwrap().unwrap();
    assert_eq!(initiator.user_id, Some(user.id));
    assert_eq!(office.slack.count(LOOKUP), 1);

    scope.db().commit().await.unwrap();
    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(true));
    assert!(conversations.find_initiator(&message).await.unwrap().is_none());

    scope.db().rollback().await.unwrap();
    office.rehearsal.stop().await;
}

#[tokio::test]
async fn an_install_link_works_once() {
    let office = Office::open().await;
    office.slack.answer(
        EXCHANGE,
        json!({
            "ok": true, "access_token": "xoxb-1", "token_type": "bot", "scope": "chat:write",
            "bot_user_id": "UB", "app_id": APP, "team": { "id": TEAM }, "authed_user": { "id": PERSON },
        }),
    );
    let scope = office.scope();
    queries::update_app_uninstalled(scope.db(), APP).await.unwrap();

    let apps = scope.get::<Apps>().await.unwrap();
    let state = async || {
        let link = apps.list(&office.bot).await.unwrap().remove(0).install_url.unwrap();
        let link = Url::parse(&link).unwrap();
        link.query_pairs().find(|(name, _)| name == "state").unwrap().1.into_owned()
    };
    let install = async |state: &str| apps.install(state, Some("code".to_owned())).await;
    let first = state().await;

    install(&first).await.unwrap();
    queries::update_app_uninstalled(scope.db(), APP).await.unwrap();
    assert!(install(&first).await.unwrap_err().to_string().contains("already used"));
    assert_eq!(office.slack.count(EXCHANGE), 1);

    let second = state().await;
    install(&second).await.unwrap();
    queries::update_app_awaiting_deletion(scope.db(), office.bot.id, None).await.unwrap();
    assert!(install(&second).await.is_err());

    scope.db().rollback().await.unwrap();
    office.rehearsal.stop().await;
}
