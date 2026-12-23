use std::collections::BTreeSet;

use sqlx::{AssertSqlSafe, query_scalar};
use tanuki::Result;
use tanuki::db::Db;

pub async fn ping(db: &Db) -> Result {
    query_scalar!("SELECT 1").fetch_one(db).await?;
    Ok(())
}

pub async fn list_applied_migrations(db: &Db, table: &str) -> Result<BTreeSet<i64>> {
    let exists = query_scalar!("SELECT to_regclass($1) IS NOT NULL", table).fetch_one(db).await?;

    if exists != Some(true) {
        return Ok(BTreeSet::new());
    }

    let versions: Vec<i64> =
        query_scalar(AssertSqlSafe(format!(r#"SELECT version FROM "{table}" WHERE success"#)))
            .fetch_all(db)
            .await?;
    Ok(versions.into_iter().collect())
}
