use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use futures::future::{join, pending};
use serde_json::{Value, json};
use tanuki::axum::body::{Body, to_bytes};
use tanuki::axum::http::request::Parts;
use tanuki::axum::http::{Request, StatusCode};
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki_core::{Running, Tanuki};
use tanuki_testing::{Database, Shutdown, settings};
use tower::ServiceExt;

const ADMIN: &str = "admin@example.org";
const PERSON: &str = "person@example.org";
const SECRET: &str = "http://10.0.0.7/?token=hidden";

#[plugin("door", roles(IdentitySource, HealthSource))]
#[derive(Clone, Default)]
struct Door {
    checks: Arc<AtomicUsize>,
}

#[plugin("swamp", roles(HealthSource))]
struct Swamp;

#[plugin("cellar", roles(HealthSource))]
struct Cellar;

impl Load for Swamp {
    fn load() -> Result<Self> {
        Ok(Self)
    }
}

impl Load for Cellar {
    fn load() -> Result<Self> {
        Ok(Self)
    }
}

impl Plugin for Door {}
impl Plugin for Swamp {}
impl Plugin for Cellar {}

#[async_trait]
impl IdentitySource for Door {
    async fn identify(&self, _: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let Some(email) = request.headers.get("x-email").and_then(|email| email.to_str().ok()) else {
            return Ok(None);
        };
        let identity = json!({ "plugin": "door", "external_id": email, "email": email });
        Ok(Some(serde_json::from_value(identity)?))
    }
}

#[async_trait]
impl HealthSource for Door {
    fn part(&self) -> Part {
        Part::named(PartKind::SignIn, "door")
    }

    async fn health(&self, _: &Scope) -> Result<PartHealth> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        Ok(PartHealth::working())
    }
}

#[async_trait]
impl HealthSource for Swamp {
    fn part(&self) -> Part {
        Part::named(PartKind::Plugin, "swamp")
    }

    async fn health(&self, _: &Scope) -> Result<PartHealth> {
        pending().await
    }
}

#[async_trait]
impl HealthSource for Cellar {
    fn part(&self) -> Part {
        Part::named(PartKind::Plugin, "cellar")
    }

    async fn health(&self, _: &Scope) -> Result<PartHealth> {
        Err(Unexpected::new(SECRET).into())
    }
}

async fn start(database: &Database, door: &Door) -> Running {
    let tanuki = || {
        let mut settings = settings(&database.url);
        settings.admin_emails = vec![ADMIN.to_owned()];
        Tanuki::new(settings).unwrap().plugin(door.clone()).plugin(Swamp).plugin(Cellar)
    };
    tanuki().migrate().await.unwrap();
    tanuki().start().await.unwrap()
}

async fn read(running: &Running, email: Option<&str>) -> (StatusCode, String) {
    let request =
        email.into_iter().fold(Request::get("/system"), |request, email| request.header("x-email", email));
    let response = running.router.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn status_of<'a>(parts: &'a [Value], kind: &str, name: Option<&str>) -> &'a str {
    let part = parts.iter().find(|part| part["kind"] == kind && part["name"].as_str() == name);
    part.unwrap()["status"].as_str().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_admin_sees_the_system() {
    let (database, door) = (Database::create().await, Door::default());
    let running = start(&database, &door).await;

    assert_eq!(read(&running, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(read(&running, Some(PERSON)).await.0, StatusCode::FORBIDDEN);
    assert_eq!(door.checks.load(Ordering::SeqCst), 0);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn slow_and_broken_parts_leave_the_others_readable() {
    let (database, door) = (Database::create().await, Door::default());
    let running = start(&database, &door).await;

    let asked = Instant::now();
    let ((status, body), again) = join(read(&running, Some(ADMIN)), read(&running, Some(ADMIN))).await;
    assert!(asked.elapsed() < Duration::from_secs(8));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again.1, body);
    assert_eq!(door.checks.load(Ordering::SeqCst), 1);
    assert!(!body.contains("10.0.0.7") && !body.contains("hidden"), "{body}");

    let parts: Vec<Value> = serde_json::from_str(&body).unwrap();
    assert_eq!(status_of(&parts, "database", None), "working");
    assert_eq!(status_of(&parts, "sign_in", Some("door")), "working");
    assert_eq!(status_of(&parts, "plugin", Some("swamp")), "not_working");
    assert_eq!(status_of(&parts, "plugin", Some("cellar")), "not_working");
    assert_eq!(status_of(&parts, "plugin_host", None), "not_set_up");
    assert_eq!(status_of(&parts, "worker", None), "not_set_up");
    assert_eq!(status_of(&parts, "computers", None), "not_set_up");
    running.stop(Shutdown::Drained).await;
}
