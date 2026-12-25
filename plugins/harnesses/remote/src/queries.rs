use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;
use tanuki::protocol::SignInStep;

use crate::models::{Account, AccountState};

pub async fn find_account(db: &Db, runtime: &str, bot_id: Uuid) -> Result<Option<Account>> {
    let query = query_as!(
        Account,
        r#"SELECT id, bot_id, state AS "state: AccountState", method, link, code, wants_code, problem,
            changed_at, seen_at
        FROM remote_accounts WHERE runtime = $1 AND bot_id = $2"#,
        runtime,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn lock_account(db: &Db, runtime: &str, bot_id: Uuid) -> Result {
    let query =
        query!("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))", format!("{runtime}:{bot_id}"));
    query.execute(db).await?;
    Ok(())
}

pub async fn save_request(db: &Db, runtime: &str, bot_id: Uuid, method: Option<&str>) -> Result {
    let query = query!(
        "INSERT INTO remote_accounts (runtime, bot_id, id, method) VALUES ($1, $2, $3, $4)
        ON CONFLICT (runtime, bot_id) DO UPDATE
        SET id = excluded.id, method = excluded.method, state = 'REQUESTED', link = NULL, code = NULL,
            wants_code = false, answer = NULL, problem = NULL, changed_at = now(), seen_at = NULL",
        runtime,
        bot_id,
        Uuid::new_v4(),
        method
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn claim_request(db: &Db, runtime: &str) -> Result<Option<Account>> {
    let query = query_as!(
        Account,
        r#"UPDATE remote_accounts SET state = 'WORKING', seen_at = now()
        WHERE id = (
            SELECT id FROM remote_accounts
            WHERE runtime = $1 AND CASE
                WHEN method IS NULL THEN
                    state = 'REQUESTED' OR state = 'WORKING' AND seen_at < now() - interval '1 minute'
                ELSE state = 'REQUESTED' AND changed_at > now() - interval '15 minutes'
            END
            ORDER BY changed_at LIMIT 1 FOR UPDATE SKIP LOCKED
        )
        RETURNING id, bot_id, state AS "state: AccountState", method, link, code, wants_code, problem,
            changed_at, seen_at"#,
        runtime
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_working(db: &Db, runtime: &str, id: Uuid) -> Result<Option<Account>> {
    let query = query_as!(
        Account,
        r#"SELECT id, bot_id, state AS "state: AccountState", method, link, code, wants_code, problem,
            changed_at, seen_at
        FROM remote_accounts WHERE runtime = $1 AND id = $2 AND state = 'WORKING' FOR UPDATE"#,
        runtime,
        id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_step(db: &Db, id: Uuid, step: Option<&SignInStep>) -> Result<Option<String>> {
    let query = query_scalar!(
        "UPDATE remote_accounts SET link = $2, code = $3, wants_code = $4 AND answer IS NULL,
            seen_at = now()
        WHERE id = $1 RETURNING answer",
        id,
        step.map(|step| &step.link),
        step.and_then(|step| step.code.as_ref()),
        step.is_some_and(|step| step.wants_code)
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_answer(db: &Db, id: Uuid, answer: &str) -> Result<bool> {
    let query = query!(
        "UPDATE remote_accounts SET answer = $2, wants_code = false
        WHERE id = $1 AND state = 'WORKING' AND answer IS NULL",
        id,
        answer
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_problem(db: &Db, id: Uuid, problem: &str) -> Result {
    let query = query!("UPDATE remote_accounts SET problem = $2, seen_at = now() WHERE id = $1", id, problem);
    query.execute(db).await?;
    Ok(())
}

pub async fn update_finished(db: &Db, id: Uuid, state: AccountState, problem: Option<&str>) -> Result {
    let query = query!(
        "UPDATE remote_accounts
        SET state = $2, problem = $3, link = NULL, code = NULL, wants_code = false, answer = NULL,
            changed_at = now()
        WHERE id = $1",
        id,
        state as _,
        problem
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_account(db: &Db, id: Uuid) -> Result {
    query!("DELETE FROM remote_accounts WHERE id = $1", id).execute(db).await?;
    Ok(())
}
