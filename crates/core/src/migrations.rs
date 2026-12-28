use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use dbos::sysdb::migrations::runner;
use sqlx::migrate::Migrator;
use sqlx::{AssertSqlSafe, PgPool, query_scalar, raw_sql};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::error::{Failure, Unexpected};
use tanuki::plugin::Plugin;
use tanuki::tracing::info;

use crate::engine::DURABLE_SCHEMA;
use crate::hosted::{Catalog, HostedPlugin, RECORD, schema_of};
use crate::queries::{health as queries, settings};

pub static CORE: Migrator = sqlx::migrate!();

const TABLE: &str = "tanuki_migrations";
const REQUEUE_PYTHON_RUNS: &str = include_str!("engine/requeue_python_runs.sql");
const LAST_ALEMBIC_REVISION: &str = "4c1d7be2a9f3";

#[derive(Debug, thiserror::Error, Failure)]
pub enum MigrationError {
    #[error(
        "this database is at Alembic revision {found}; upgrade it to {LAST_ALEMBIC_REVISION} with the last \
         Python release first"
    )]
    #[failure(permanent)]
    TooOld { found: String },
    #[error("the database is missing migrations from {table}; run `tanuki migrate` before you start Tanuki")]
    #[failure(permanent)]
    Missing { table: String },
}

pub async fn migrate(pool: &PgPool, plugins: &[Arc<dyn Plugin>], catalog: &Catalog) -> Result {
    check_origin(pool).await?;

    for (table, migrator) in owned(plugins) {
        migrator.run(pool).await.map_err(Unexpected::new)?;
        info!(table, "migrations applied");
    }

    let db = Db::new(pool.clone());
    let mut wanted: BTreeSet<_> = settings::list_added_plugins(&db).await?.into_iter().collect();
    wanted.extend(plugins.iter().map(|plugin| plugin.name().to_owned()));
    db.commit().await?;
    catalog.migrate(pool, &wanted).await?;

    migrate_engine(pool).await?;
    raw_sql(REQUEUE_PYTHON_RUNS).execute(pool).await?;
    Ok(())
}

pub async fn check_applied(db: &Db, plugins: &[Arc<dyn Plugin>]) -> Result {
    for (table, migrator) in all(plugins) {
        let applied = queries::list_applied_migrations(db, &table).await?;

        if !expected(&migrator).is_subset(&applied) {
            return Err(MigrationError::Missing { table }.into());
        }
    }

    Ok(())
}

pub async fn migrate_engine(pool: &PgPool) -> Result {
    runner::run(pool, DURABLE_SCHEMA, true).await.map_err(Unexpected::new)?;
    Ok(())
}

pub fn all(plugins: &[Arc<dyn Plugin>]) -> Vec<(String, Migrator)> {
    owned(plugins).into_iter().chain(hosted(plugins)).collect()
}

fn hosted(plugins: &[Arc<dyn Plugin>]) -> Vec<(String, Migrator)> {
    let hosted = plugins.iter().filter_map(HostedPlugin::of);
    let migrated = hosted.filter_map(|plugin| Some((plugin.label(), plugin.definition.migrator?)));

    migrated
        .map(|(name, migrator)| (format!("{}.{RECORD}{name}", schema_of(name)), copy_of(migrator)))
        .collect()
}

fn owned(plugins: &[Arc<dyn Plugin>]) -> Vec<(String, Migrator)> {
    let core = (TABLE.to_owned(), &CORE);
    let mut known = HashSet::new();
    let offered = plugins
        .iter()
        .filter_map(|plugin| Some((format!("{TABLE}_{}", plugin.schema_name()), plugin.migrations()?)))
        .filter(|(table, _)| known.insert(table.clone()));

    [core]
        .into_iter()
        .chain(offered)
        .map(|(table, migrator)| (table.clone(), stored_in(table, migrator)))
        .collect()
}

pub fn expected(migrator: &Migrator) -> BTreeSet<i64> {
    migrator.iter().map(|migration| migration.version).collect()
}

fn stored_in(table: String, migrator: &'static Migrator) -> Migrator {
    Migrator {
        migrations: Cow::Borrowed(&migrator.migrations),
        table_name: Cow::Owned(table),
        ..Migrator::DEFAULT
    }
}

fn copy_of(migrator: &'static Migrator) -> Migrator {
    stored_in(migrator.table_name.to_string(), migrator)
}

async fn check_origin(pool: &PgPool) -> Result {
    let managed: bool =
        query_scalar("SELECT to_regclass('alembic_version') IS NOT NULL").fetch_one(pool).await?;

    if !managed {
        return Ok(());
    }

    let found: Option<String> =
        query_scalar(AssertSqlSafe("SELECT version_num FROM alembic_version")).fetch_optional(pool).await?;

    match found {
        Some(found) if found != LAST_ALEMBIC_REVISION => Err(MigrationError::TooOld { found }.into()),
        _ => Ok(()),
    }
}
