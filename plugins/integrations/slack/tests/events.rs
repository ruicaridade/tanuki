use hmac::{Hmac, KeyInit, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use sqlx::{query, query_as};
use tanuki::axum::body::Body;
use tanuki::axum::extract::Request;
use tanuki::axum::http::StatusCode;
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::secrets::SecretSeal;
use tanuki_slack::{
    Slack, SlackAppDeletionFailed, SlackChannelRestricted, SlackWorkspaceRemovalRequested,
    SlackWorkspaceRemoved,
};
use tanuki_testing::rehearsal::{Rehearsal, SECRET_KEY, echo};
use tanuki_testing::{emit, scope};

const SECRET: &str = "signing secret";
const HOUR: i64 = 60 * 60;

struct Office {
    rehearsal: Rehearsal,
}

impl Office {
    async fn open() -> Self {
        let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(Slack)).await;
        let bot = rehearsal.add_bot("scout").await;
        let scope = scope(&rehearsal.running);
        let sealed = SecretSeal::new(Some(&SECRET_KEY.into())).seal(SECRET).unwrap();

        query(
            "INSERT INTO slack_workspaces (id, team_id, user_id, refresh_token_sealed, access_token_sealed,
                access_expires_at, created_at, updated_at)
            VALUES ($1, 'T1', 'U1', '', '', now(), now(), now())",
        )
        .bind(bot.id)
        .execute(scope.db())
        .await
        .unwrap();
        query(
            "INSERT INTO slack_apps (id, bot_id, workspace_id, status, app_id, signing_secret_sealed,
                created_at, updated_at)
            VALUES ($1, $1, $1, 'CREATED', 'A1', $2, now(), now())",
        )
        .bind(bot.id)
        .bind(sealed)
        .execute(scope.db())
        .await
        .unwrap();
        scope.db().commit().await.unwrap();

        Self { rehearsal }
    }

    async fn await_secret(&self, minutes: i32) {
        let scope = scope(&self.rehearsal.running);
        query(
            "INSERT INTO slack_apps (id, bot_id, workspace_id, status, created_at, updated_at)
            SELECT $1, $1, id, 'PENDING', now(), now() - make_interval(mins => $2) FROM slack_workspaces",
        )
        .bind(Uuid::now_v7())
        .bind(minutes)
        .execute(scope.db())
        .await
        .unwrap();
        scope.db().commit().await.unwrap();
    }

    async fn send(&self, body: &Value, secret: &str, age: i64) -> StatusCode {
        let (body, timestamp) = (body.to_string(), utc_now().timestamp() - age);
        let signed = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
            .unwrap()
            .chain_update(format!("v0:{timestamp}:{body}"));
        let signature = format!("v0={}", hex::encode(signed.finalize().into_bytes()));
        let request = Request::post("/events/slack")
            .header("x-slack-request-timestamp", timestamp)
            .header("x-slack-signature", signature);

        self.rehearsal.deliver(request.body(Body::from(body)).unwrap()).await
    }
}

fn converted() -> Value {
    json!({
        "type": "event_callback",
        "api_app_id": "A1",
        "team_id": "T1",
        "event_id": "Ev1",
        "event": {
            "type": "message",
            "subtype": "channel_convert_to_private",
            "channel": "C1",
            "channel_type": "group",
            "user": "U1",
            "ts": "1700000000.000100",
        },
    })
}

#[tokio::test]
async fn an_event_needs_a_recent_signature() {
    let office = Office::open().await;
    let unsigned = Request::post("/events/slack").body(Body::from(converted().to_string())).unwrap();

    assert_eq!(office.rehearsal.deliver(unsigned).await, StatusCode::UNAUTHORIZED);
    assert_eq!(office.send(&converted(), SECRET, HOUR).await, StatusCode::UNAUTHORIZED);
    assert_eq!(office.send(&converted(), SECRET, -HOUR).await, StatusCode::UNAUTHORIZED);
    assert_eq!(office.send(&converted(), "another secret", 0).await, StatusCode::UNAUTHORIZED);
    assert_eq!(office.send(&converted(), SECRET, 0).await, StatusCode::OK);

    let events = office.rehearsal.settle().await;
    let restricted = events.iter().find_map(Occurrence::on::<SlackChannelRestricted>).unwrap();
    assert_eq!(restricted.conversation_prefix(), "slack:T1:C1:");
    assert_eq!(restricted.memory_actor_id(), "private-slack-T1-C1");

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn a_challenge_is_answered_unverified_only_while_an_app_is_being_set_up() {
    let office = Office::open().await;
    let challenge = json!({ "type": "url_verification", "challenge": "abc" });
    let padded = json!({ "type": "url_verification", "challenge": "abc", "token": "x".repeat(5000) });

    assert_eq!(office.send(&challenge, SECRET, 0).await, StatusCode::OK);
    assert_eq!(office.send(&padded, SECRET, 0).await, StatusCode::UNAUTHORIZED);
    assert_eq!(office.send(&challenge, "unknown", 0).await, StatusCode::UNAUTHORIZED);

    office.await_secret(11).await;
    assert_eq!(office.send(&challenge, "unknown", 0).await, StatusCode::UNAUTHORIZED);

    office.await_secret(1).await;
    assert_eq!(office.send(&challenge, "unknown", 0).await, StatusCode::OK);
    assert_eq!(office.send(&challenge, "unknown", HOUR).await, StatusCode::UNAUTHORIZED);

    office.rehearsal.stop().await;
}

#[tokio::test]
async fn an_app_that_slack_still_has_keeps_its_id_but_no_access() {
    let office = Office::open().await;
    emit(&office.rehearsal.running, SlackWorkspaceRemovalRequested { team_id: "T1".to_owned() }).await;

    let events = office.rehearsal.settle().await;
    assert!(events.iter().any(|event| event.is::<SlackAppDeletionFailed>()));
    assert!(!events.iter().any(|event| event.is::<SlackWorkspaceRemoved>()));
    assert_eq!(office.send(&converted(), SECRET, 0).await, StatusCode::UNAUTHORIZED);

    let scope = scope(&office.rehearsal.running);
    let find = "SELECT app_id, status, failure_reason, signing_secret_sealed, removing
        FROM slack_apps JOIN slack_workspaces ON slack_workspaces.id = workspace_id";
    let (app_id, status, reason, secret, removing): (String, String, String, Option<String>, bool) =
        query_as(find).fetch_one(scope.db()).await.unwrap();
    assert_eq!((&*app_id, &*status, secret, removing), ("A1", "AWAITING_DELETION", None, true));
    assert!(reason.starts_with("Slack didn't delete the app"), "{reason}");

    drop(scope);
    office.rehearsal.stop().await;
}
