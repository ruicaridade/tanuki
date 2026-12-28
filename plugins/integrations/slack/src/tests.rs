use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{
    EventQuestion, InitiatorAnswer, PluginBot, PluginEvent, PluginFailure, PluginIdentity, PluginUser,
};
use tanuki_testing::Database;
use tanuki_testing::program::{Program, StandIn, admin, occurrence, plugin_bot, sealed};
use tokio::time::timeout;

use crate::api::SlackApi;
use crate::events::{
    Event, SlackAppDeleted, SlackAppDeletionFailed, SlackAppDeletionRequested, SlackAppForgotten,
    SlackMessageReceived, SlackWorkspaceRemovalRequested, SlackWorkspaceRemoved,
};
use crate::models::{App, AppCredentials, WorkspaceTokens};
use crate::schema::SlackAppStatus;
use crate::{Slack, queries};

const TEAM: &str = "T1";
const APP: &str = "A1";
const PERSON: &str = "U1";
const EMAIL: &str = "person@example.org";
const DELETE: &str = "apps.manifest.delete";
const LOOKUP: &str = "users.info";
const LINKED: &str = "plugin-api/users/linked";
const LOCK_WAIT: Duration = Duration::from_millis(500);

struct Office {
    slack: Arc<StandIn>,
    program: Program,
    db: PgPool,
    bot: PluginBot,
}

impl Office {
    async fn open() -> Self {
        let db = Database::migrated(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).await;
        let slack = StandIn::open().await;
        let api = Arc::new(SlackApi::reach(&slack.address).unwrap());
        let program = Program::start(Slack { api, db: db.clone() }).await;
        let bot = plugin_bot("scout");

        let tokens = WorkspaceTokens {
            team_id: TEAM.to_owned(),
            user_id: "U0".to_owned(),
            refresh_token_sealed: sealed("refresh"),
            access_token_sealed: sealed("access"),
            access_expires_at: Utc::now() + TimeDelta::days(1),
        };
        let workspace = queries::create_workspace(&db, &tokens).await.unwrap();
        queries::create_pending_app(&db, bot.id, workspace.id).await.unwrap();

        let app = queries::get_bot_app(&db, bot.id, TEAM).await.unwrap();
        let credentials = AppCredentials {
            app_id: APP.to_owned(),
            client_id: "client".to_owned(),
            client_secret_sealed: sealed("client secret"),
            signing_secret_sealed: sealed("signing secret"),
            manifest_digest: "digest".to_owned(),
        };
        assert!(queries::update_app_credentials(&db, app.id, &credentials).await.unwrap());
        queries::update_app_installed(&db, app.id, &sealed("bot"), "UB").await.unwrap();

        Self { slack, program, db, bot }
    }

    fn refuse(&self, method: &str, code: &str) {
        self.slack.answer(method, json!({ "ok": false, "error": code }));
    }

    async fn app(&self) -> Option<App> {
        queries::find_bot_app(&self.db, self.bot.id, TEAM).await.unwrap()
    }

    async fn removing(&self) -> Option<bool> {
        queries::find_workspace(&self.db, TEAM).await.unwrap().map(|workspace| workspace.removing)
    }

    async fn remove_workspace(&self) -> Vec<PluginEvent> {
        let request = SlackWorkspaceRemovalRequested { team_id: TEAM.to_owned() };
        self.run("remove_workspace", request.event().unwrap()).await
    }

    async fn run(&self, hook: &str, event: PluginEvent) -> Vec<PluginEvent> {
        let mut events = self.program.hook(hook, event).await.unwrap();
        let requested = events.iter().filter(|event| event.event_type == SlackAppDeletionRequested::NAME);

        for request in requested.cloned().collect::<Vec<_>>() {
            events.extend(self.program.hook("delete_app", request).await.unwrap());
        }

        events
    }

    async fn forget(&self, route: &str, user: &PluginUser) -> StatusCode {
        let parameters = [("team_id", TEAM), ("app_id", APP)];
        let mut request = self.program.web_request("POST", route);
        request.parameters = parameters.map(|(name, value)| (name.to_owned(), value.to_owned())).into();
        request.user = Some(user.clone());
        StatusCode::from_u16(self.program.request(&request).await.status).unwrap()
    }

    async fn forget_app(&self, user: &PluginUser) -> StatusCode {
        self.forget("/workspaces/{team_id}/apps/{app_id}/forget", user).await
    }

    async fn forget_workspace(&self, user: &PluginUser) -> StatusCode {
        self.forget("/workspaces/{team_id}/forget", user).await
    }

    fn link(&self) -> PluginUser {
        let user = PluginUser { email: EMAIL.to_owned(), admin: false, ..admin() };
        self.program.core.answer(LINKED, json!(user));
        user
    }

    async fn initiator(&self) -> Result<InitiatorAnswer, PluginFailure> {
        let message = SlackMessageReceived {
            team_id: TEAM.to_owned(),
            channel_id: "C1".to_owned(),
            channel_type: Some("channel".to_owned()),
            ts: "1700000000.000100".to_owned(),
            thread_ts: None,
            user_id: Some(PERSON.to_owned()),
            author_is_bot: false,
            posted_by_bot_id: None,
            direct_to_user_id: None,
            mentioned_user_ids: Vec::new(),
            is_thread_reply: false,
            text: "Hello".to_owned(),
            files: Vec::new(),
        };
        let event = occurrence(message.event().unwrap());
        let question = EventQuestion { event, bot: None, core: self.program.access() };
        self.program.ask("initiator", &question).await
    }

    async fn outlive_check(&self) {
        let member = queries::find_member(&self.db, TEAM, PERSON).await.unwrap().unwrap();
        queries::update_member(&self.db, TEAM, PERSON, member.confirmed, Utc::now()).await.unwrap();
    }
}

fn find<E: Event>(events: &[PluginEvent]) -> Option<E> {
    let event = events.iter().find(|event| event.event_type == E::NAME)?;
    Some(serde_json::from_value(event.data.clone().into()).unwrap())
}

fn person(deleted: bool) -> Value {
    json!({ "ok": true, "user": { "team_id": TEAM, "deleted": deleted, "profile": { "email": EMAIL } } })
}

fn assert_locked_out(app: &App) {
    assert_eq!(app.status, SlackAppStatus::AwaitingDeletion);
    assert_eq!(app.app_id.as_deref(), Some(APP));
    assert_eq!((&app.bot_token_sealed, &app.signing_secret_sealed), (&None, &None));
    assert_eq!(app.client_secret_sealed, None);
}

#[tokio::test]
async fn a_linked_person_who_left_slack_starts_turns_as_nobody() {
    let office = Office::open().await;
    office.program.core.answer(LINKED, Value::Null);
    office.slack.answer(LOOKUP, person(false));

    let identity = PluginIdentity { external_id: format!("{TEAM}:{PERSON}"), email: EMAIL.to_owned() };
    let introduced = InitiatorAnswer { known: true, user_id: None, identity: Some(identity) };
    assert_eq!(office.initiator().await.unwrap(), introduced);

    let user = office.link();
    let known = InitiatorAnswer { known: true, user_id: Some(user.id), identity: None };
    assert_eq!(office.initiator().await.unwrap(), known);
    assert_eq!(office.slack.requests(LOOKUP).len(), 1);

    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(true));
    assert_eq!(office.initiator().await.unwrap(), InitiatorAnswer::default());
}

#[tokio::test]
async fn a_person_is_checked_again_once_the_last_check_is_old() {
    let office = Office::open().await;
    office.link();
    office.slack.go_down(LOOKUP);
    assert!(office.initiator().await.is_err());

    office.slack.answer(LOOKUP, person(false));
    assert!(office.initiator().await.unwrap().known);
    office.slack.answer(LOOKUP, person(true));
    assert!(office.initiator().await.unwrap().known);
    assert_eq!(office.slack.requests(LOOKUP).len(), 2);

    office.outlive_check().await;
    office.slack.go_down(LOOKUP);
    assert!(office.initiator().await.unwrap().known);

    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(true));
    assert!(!office.initiator().await.unwrap().known);

    office.outlive_check().await;
    office.slack.go_down(LOOKUP);
    assert!(!office.initiator().await.unwrap().known);

    office.outlive_check().await;
    office.slack.answer(LOOKUP, person(false));
    assert!(office.initiator().await.unwrap().known);

    office.outlive_check().await;
    office.refuse(LOOKUP, "user_not_found");
    assert!(!office.initiator().await.unwrap().known);
}

#[tokio::test]
async fn a_workspace_leaves_once_slack_has_deleted_its_apps() {
    let office = Office::open().await;
    office.refuse(DELETE, "not_allowed");

    let events = office.remove_workspace().await;
    let failed: SlackAppDeletionFailed = find(&events).unwrap();
    assert_eq!((&*failed.app_id, &*failed.reason), (APP, "not_allowed"));
    assert!(find::<SlackWorkspaceRemoved>(&events).is_none());

    let app = office.app().await.unwrap();
    assert_locked_out(&app);
    assert_eq!(app.failure_reason.as_deref(), Some("Slack didn't delete the app: not_allowed"));
    assert_eq!(office.removing().await, Some(true));

    office.slack.answer(DELETE, json!({ "ok": true }));
    let events = office.remove_workspace().await;
    assert!(find::<SlackAppDeleted>(&events).is_some());
    assert!(find::<SlackWorkspaceRemoved>(&events).is_some());
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, None);
}

#[tokio::test]
async fn a_deletion_is_repeated_while_slack_is_down() {
    let office = Office::open().await;
    let request = office.app().await.unwrap().deletion();
    let attempt = async |repeats| {
        let request = SlackAppDeletionRequested { repeats, ..request.clone() };
        office.program.hook("delete_app", request.event().unwrap()).await.unwrap()
    };

    office.slack.go_down(DELETE);
    let events = attempt(0).await;
    let repeated: SlackAppDeletionRequested = find(&events).unwrap();
    assert_eq!((events.len(), repeated.repeats, events[0].delay_seconds), (1, 1, Some(60)));
    assert_locked_out(&office.app().await.unwrap());

    let events = attempt(4).await;
    assert_eq!(events.len(), 1);
    assert!(find::<SlackAppDeletionFailed>(&events).is_some());

    office.slack.answer(DELETE, json!({ "ok": true }));
    let events = attempt(1).await;
    assert_eq!(events.len(), 1);
    assert!(find::<SlackAppDeleted>(&events).is_some());
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, Some(false));
}

#[tokio::test]
async fn an_admin_can_forget_only_what_awaits_deletion() {
    let office = Office::open().await;
    let admin = admin();
    assert_eq!(office.forget_app(&admin).await, StatusCode::NOT_FOUND);
    assert_eq!(office.forget_workspace(&admin).await, StatusCode::CONFLICT);

    office.refuse(DELETE, "not_allowed");
    let data = json!({ "bot_id": office.bot.id, "name": office.bot.name });
    let deleted = PluginEvent {
        event_type: "bot.deleted".to_owned(),
        data: data.as_object().unwrap().clone(),
        ..PluginEvent::default()
    };
    office.run("delete_apps", deleted).await;
    assert_locked_out(&office.app().await.unwrap());
    assert_eq!(office.removing().await, Some(false));

    assert_eq!(office.forget_app(&admin).await, StatusCode::NO_CONTENT);
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, Some(false));
    assert_eq!(office.slack.requests(DELETE).len(), 1);
}

#[tokio::test]
async fn forgetting_a_workspace_forgets_the_apps_slack_kept() {
    let office = Office::open().await;
    let admin = admin();
    office.refuse(DELETE, "not_allowed");
    office.remove_workspace().await;

    assert_eq!(office.forget_workspace(&admin).await, StatusCode::NO_CONTENT);

    let events = office.program.emitted();
    let forgotten: SlackAppForgotten = find(&events).unwrap();
    assert_eq!((forgotten.app_id.as_deref(), forgotten.forgotten_by), (Some(APP), admin.id));
    assert!(find::<SlackWorkspaceRemoved>(&events).is_some());
    assert!(office.app().await.is_none());
    assert_eq!(office.removing().await, None);
}

#[tokio::test]
async fn no_bot_joins_a_workspace_that_is_being_removed() {
    let office = Office::open().await;
    let latecomer = plugin_bot("latecomer");
    let workspace = queries::find_workspace(&office.db, TEAM).await.unwrap().unwrap();

    let mut removal = office.db.begin().await.unwrap();
    queries::update_workspace_removing(&mut *removal, workspace.id).await.unwrap();

    let mut request = office.program.web_request("POST", "/bots/{name}/apps");
    request.bot = Some(latecomer.clone());
    request.body_base64 = STANDARD.encode(json!({ "team_id": TEAM }).to_string());
    let mut joining = Box::pin(office.program.request(&request));
    assert!(timeout(LOCK_WAIT, &mut joining).await.is_err());

    removal.commit().await.unwrap();
    assert_eq!(joining.await.status, StatusCode::CONFLICT);
    assert!(queries::find_bot_app(&office.db, latecomer.id, TEAM).await.unwrap().is_none());
}
