use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::future::BoxFuture;
use futures::stream::{BoxStream, StreamExt, TryStreamExt};
use serde_json::Value;
use sqlx::postgres::{PgPool, PgQueryResult, PgRow, PgStatement, PgTypeInfo};
use sqlx::{Describe, Either, Execute, Executor, PgConnection, Postgres, SqlStr, Transaction, query_scalar};
use tokio::sync::{MappedMutexGuard, Mutex, MutexGuard};

use crate::error::Result;
use crate::schema::JsonObject;

const NUL: char = '\0';

pub fn storable_text(text: &str) -> Cow<'_, str> {
    if text.contains(NUL) { text.replace(NUL, "").into() } else { text.into() }
}

pub fn storable_json(value: Value) -> Value {
    match value {
        Value::String(text) if text.contains(NUL) => text.replace(NUL, "").into(),
        Value::Array(items) => items.into_iter().map(storable_json).collect(),
        Value::Object(fields) => storable_fields(fields).into(),
        plain => plain,
    }
}

pub fn storable_fields(fields: JsonObject) -> JsonObject {
    fields
        .into_iter()
        .map(|(name, field)| (storable_text(&name).into_owned(), storable_json(field)))
        .collect()
}

type Step = Either<PgQueryResult, PgRow>;

#[derive(Clone)]
pub struct Db {
    pool: PgPool,
    transaction: Arc<Mutex<Option<Transaction<'static, Postgres>>>>,
    savepoints: Arc<AtomicUsize>,
}

impl Db {
    pub fn new(pool: PgPool) -> Self {
        Self { pool, transaction: Arc::default(), savepoints: Arc::default() }
    }

    pub fn separate(&self) -> Self {
        Self::new(self.pool.clone())
    }

    pub async fn commit(&self) -> Result {
        if let Some(transaction) = self.transaction.lock().await.take() {
            transaction.commit().await?;
        }

        Ok(())
    }

    pub async fn rollback(&self) -> Result {
        if let Some(transaction) = self.transaction.lock().await.take() {
            transaction.rollback().await?;
        }

        Ok(())
    }

    pub async fn release(&self) -> Result {
        let mut open = self.transaction.lock().await;
        let Some(transaction) = open.as_mut().filter(|_| self.savepoints.load(Ordering::Acquire) == 0) else {
            return Ok(());
        };
        let unused = query_scalar!(
            r#"SELECT pg_current_xact_id_if_assigned() IS NULL AND NOT EXISTS (
                SELECT 1 FROM pg_locks WHERE pid = pg_backend_pid() AND locktype = 'advisory'
            ) AS "unused!""#
        );

        if unused.fetch_one(&mut **transaction).await?
            && let Some(transaction) = open.take()
        {
            transaction.commit().await?;
        }

        Ok(())
    }

    pub async fn nested<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
        if self.transaction.lock().await.is_none() {
            let outcome = work.await;

            if outcome.is_err() {
                self.rollback().await?;
            }

            return outcome;
        }

        self.execute("SAVEPOINT nested").await?;
        self.savepoints.fetch_add(1, Ordering::AcqRel);
        let outcome = work.await;
        self.savepoints.fetch_sub(1, Ordering::AcqRel);

        if outcome.is_err() {
            self.execute("ROLLBACK TO SAVEPOINT nested").await?;
        }

        self.execute("RELEASE SAVEPOINT nested").await?;
        outcome
    }

    async fn connection(&self) -> sqlx::Result<MappedMutexGuard<'_, PgConnection>> {
        let mut transaction = self.transaction.lock().await;

        if transaction.is_none() {
            *transaction = Some(self.pool.begin().await?);
        }

        MutexGuard::try_map(transaction, |open| open.as_deref_mut()).map_err(|_| sqlx::Error::PoolClosed)
    }
}

impl fmt::Debug for Db {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Db")
    }
}

impl<'c> Executor<'c> for &'c Db {
    type Database = Postgres;

    fn fetch_many<'e, 'q: 'e, E>(self, query: E) -> BoxStream<'e, sqlx::Result<Step>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        futures::stream::once(async move {
            let mut connection = self.connection().await?;
            let steps: Vec<Step> = (&mut *connection).fetch_many(query).try_collect().await?;
            Ok::<_, sqlx::Error>(futures::stream::iter(steps.into_iter().map(Ok)))
        })
        .try_flatten()
        .boxed()
    }

    fn fetch_optional<'e, 'q: 'e, E>(self, query: E) -> BoxFuture<'e, sqlx::Result<Option<PgRow>>>
    where
        'c: 'e,
        E: 'q + Execute<'q, Postgres>,
    {
        Box::pin(async move {
            let mut connection = self.connection().await?;
            (&mut *connection).fetch_optional(query).await
        })
    }

    fn prepare_with<'e>(
        self,
        sql: SqlStr,
        parameters: &'e [PgTypeInfo],
    ) -> BoxFuture<'e, sqlx::Result<PgStatement>>
    where
        'c: 'e,
    {
        Box::pin(async move {
            let mut connection = self.connection().await?;
            (&mut *connection).prepare_with(sql, parameters).await
        })
    }

    fn describe<'e>(self, sql: SqlStr) -> BoxFuture<'e, sqlx::Result<Describe<Postgres>>>
    where
        'c: 'e,
    {
        Box::pin(async move {
            let mut connection = self.connection().await?;
            (&mut *connection).describe(sql).await
        })
    }
}
