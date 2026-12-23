use std::path::PathBuf;
use std::time::Duration;

use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tanuki::plugin::Plugin;
use tanuki::prelude::*;
use tanuki::settings::Settings;
use tanuki_core::{Running, Tanuki};

pub struct Database {
    pub url: String,
}

impl Database {
    pub async fn create() -> Self {
        let server =
            std::env::var("TANUKI_TEST_DATABASE_URL").expect("TANUKI_TEST_DATABASE_URL names a server");
        let name = format!("tanuki_test_{}", Uuid::now_v7().simple());
        let mut connection = PgConnection::connect(&server).await.unwrap();
        sqlx::query(AssertSqlSafe(format!("CREATE DATABASE {name}"))).execute(&mut connection).await.unwrap();

        let mut url = url::Url::parse(&server).unwrap();
        url.set_path(&name);
        Self { url: url.into() }
    }
}

pub fn settings(url: &str) -> Settings {
    serde_json::from_value(serde_json::json!({ "database_url": url, "execution_concurrency": 4 })).unwrap()
}

pub async fn start(url: &str, plugin: impl Plugin + Clone) -> Running {
    Tanuki::new(settings(url)).unwrap().plugin(plugin.clone()).migrate().await.unwrap();
    Tanuki::new(settings(url)).unwrap().plugin(plugin).start().await.unwrap()
}

pub async fn emit(running: &Running, event: impl Emit) -> Uuid {
    let scope = Scope::open(running.context.container.clone(), None);
    let envelope = scope.events().emit(event).await.unwrap();
    scope.db().commit().await.unwrap();
    envelope.id
}

pub async fn wait_for(running: &Running, key: &str) -> Occurrence {
    let waited = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let scope = Scope::open(running.context.container.clone(), None);

            if let Some(event) = running.log().find(scope.db(), key).await.unwrap() {
                return event;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    waited.await.unwrap_or_else(|_| panic!("{key} never arrived"))
}

pub fn lines(path: &PathBuf) -> usize {
    std::fs::read_to_string(path).unwrap_or_default().lines().count()
}
