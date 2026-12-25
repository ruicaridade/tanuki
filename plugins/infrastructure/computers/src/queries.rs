use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;
use tanuki::protocol::{DiskUse, IsolationPolicy};

use crate::isolation::IsolationLevel;
use crate::models::{Computer, ComputerState, Login, LoginAgent};

const LOCK: i64 = 0x7461_6e75_6b69;

macro_rules! computers {
    ($condition:literal $(, $argument:expr)*) => {
        query_as!(
            Computer,
            r#"SELECT bot_id, state AS "state: ComputerState", changed_at, used_at, seen_at,
                last_turn_id, policy AS "policy: Json<IsolationPolicy>", level AS "level: IsolationLevel",
                image, address, token, certificate, problem, failed_at, erasing, disk_used, disk_size,
                background, has_agents, updated_at
            FROM computers "# + $condition
            $(, $argument)*
        )
    };
}

pub async fn lock_computers(db: &Db) -> Result {
    query!("SELECT pg_advisory_xact_lock($1)", LOCK).execute(db).await?;
    Ok(())
}

pub async fn find_computer(db: &Db, bot_id: Uuid) -> Result<Option<Computer>> {
    Ok(computers!("WHERE bot_id = $1", bot_id).fetch_optional(db).await?)
}

pub async fn list_computers(db: &Db) -> Result<Vec<Computer>> {
    Ok(computers!("ORDER BY bot_id").fetch_all(db).await?)
}

pub async fn find_next_waiting(db: &Db) -> Result<Option<Computer>> {
    let waiting = computers!(
        "WHERE state = 'WAITING' AND EXISTS (
            SELECT FROM computers_uses AS active WHERE active.bot_id = computers.bot_id AND active.until > now()
        ) ORDER BY requested_at LIMIT 1"
    );
    Ok(waiting.fetch_optional(db).await?)
}

pub async fn list_unused(db: &Db) -> Result<Vec<Computer>> {
    let unused = computers!(
        "WHERE state = 'AWAKE' AND NOT EXISTS (
            SELECT FROM computers_uses AS active WHERE active.bot_id = computers.bot_id AND active.until > now()
        ) ORDER BY used_at NULLS FIRST"
    );
    Ok(unused.fetch_all(db).await?)
}

pub async fn count_state(db: &Db, state: ComputerState) -> Result<i64> {
    let query = query_scalar!(r#"SELECT count(*) AS "count!" FROM computers WHERE state = $1"#, state as _);
    Ok(query.fetch_one(db).await?)
}

pub async fn count_up(db: &Db) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM computers WHERE state IN ('STARTING', 'AWAKE', 'STOPPING')"#
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn save_wanted(db: &Db, bot_id: Uuid, policy: &IsolationPolicy) -> Result {
    let query = query!(
        "INSERT INTO computers (bot_id, policy) VALUES ($1, $2)
        ON CONFLICT (bot_id) DO UPDATE SET policy = excluded.policy
        WHERE computers.state IN ('ASLEEP', 'WAITING')",
        bot_id,
        Json(policy) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_state(db: &Db, bot_id: Uuid, state: ComputerState) -> Result {
    let query = query!(
        "UPDATE computers SET state = $2, changed_at = now(),
            requested_at = CASE WHEN $2 = 'WAITING' THEN coalesce(requested_at, now()) ELSE requested_at END
        WHERE bot_id = $1",
        bot_id,
        state as _
    );
    query.execute(db).await?;
    Ok(())
}

pub struct Prepared<'a> {
    pub policy: &'a IsolationPolicy,
    pub level: IsolationLevel,
    pub image: &'a str,
    pub token: &'a str,
    pub certificate: &'a str,
}

pub async fn update_prepared(db: &Db, bot_id: Uuid, prepared: &Prepared<'_>) -> Result {
    let query = query!(
        "UPDATE computers
        SET policy = $2, level = $3, image = $4, token = $5, certificate = $6, address = NULL
        WHERE bot_id = $1",
        bot_id,
        Json(prepared.policy) as _,
        prepared.level as _,
        prepared.image,
        prepared.token,
        prepared.certificate
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_awake(db: &Db, bot_id: Uuid, address: &str) -> Result {
    let query = query!(
        "UPDATE computers
        SET state = 'AWAKE', changed_at = now(), used_at = now(), seen_at = now(), requested_at = NULL,
            address = $2, problem = NULL, failed_at = NULL, background = 0
        WHERE bot_id = $1",
        bot_id,
        address
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_asleep(db: &Db, bot_id: Uuid, problem: Option<&str>) -> Result {
    let query = query!(
        "UPDATE computers
        SET state = 'ASLEEP', changed_at = now(), requested_at = NULL, address = NULL, token = NULL,
            certificate = NULL, background = 0, erasing = false, problem = $2,
            failed_at = CASE WHEN $2::text IS NULL THEN NULL ELSE clock_timestamp() END
        WHERE bot_id = $1",
        bot_id,
        problem
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_seen(db: &Db, bot_id: Uuid, disk: DiskUse, background: u32) -> Result {
    let query = query!(
        "UPDATE computers
        SET seen_at = now(), disk_used = $2, disk_size = $3, background = $4
        WHERE bot_id = $1 AND state = 'AWAKE'",
        bot_id,
        i64::try_from(disk.used).unwrap_or(i64::MAX),
        i64::try_from(disk.size).unwrap_or(i64::MAX),
        i32::try_from(background).unwrap_or(i32::MAX)
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_erasing(db: &Db, bot_id: Uuid) -> Result {
    let query = query!(
        "UPDATE computers SET erasing = true, disk_used = NULL, disk_size = NULL WHERE bot_id = $1",
        bot_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_has_agents(db: &Db, bot_id: Uuid) -> Result {
    let query = query!("UPDATE computers SET has_agents = true WHERE bot_id = $1 AND NOT has_agents", bot_id);
    query.execute(db).await?;
    Ok(())
}

pub async fn update_updated(db: &Db, bot_id: Uuid) -> Result {
    query!("UPDATE computers SET updated_at = now() WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn delete_computer(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM computers WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn delete_logins(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM computers_logins WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn save_use(db: &Db, turn_id: Uuid, bot_id: Uuid, until: DateTime<Utc>) -> Result<DateTime<Utc>> {
    let query = query_scalar!(
        "INSERT INTO computers_uses (turn_id, bot_id, until, since) VALUES ($1, $2, $3, clock_timestamp())
        ON CONFLICT (turn_id) DO UPDATE SET until = greatest(computers_uses.until, excluded.until)
        RETURNING since",
        turn_id,
        bot_id,
        until
    );
    let since = query.fetch_one(db).await?;

    query!(
        "UPDATE computers SET used_at = clock_timestamp(), last_turn_id = $2 WHERE bot_id = $1",
        bot_id,
        turn_id
    )
    .execute(db)
    .await?;
    Ok(since)
}

pub async fn extend_use(db: &Db, turn_id: Uuid, until: DateTime<Utc>) -> Result {
    let query = query!(
        "WITH extended AS (
            UPDATE computers_uses SET until = $2
            WHERE turn_id = $1 AND until < $2::timestamptz - interval '1 minute'
            RETURNING bot_id
        )
        UPDATE computers SET used_at = clock_timestamp() FROM extended WHERE computers.bot_id = extended.bot_id",
        turn_id,
        until
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_use(db: &Db, turn_id: Uuid) -> Result<Option<Uuid>> {
    let query = query_scalar!("DELETE FROM computers_uses WHERE turn_id = $1 RETURNING bot_id", turn_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn delete_expired_uses(db: &Db) -> Result {
    query!("DELETE FROM computers_uses WHERE until < now()").execute(db).await?;
    Ok(())
}

pub async fn take_untold_uses(db: &Db) -> Result<Vec<(Uuid, Uuid)>> {
    let query = query!(
        "UPDATE computers_uses AS active SET told = true FROM computers
        WHERE computers.bot_id = active.bot_id AND computers.state = 'WAITING' AND NOT active.told
            AND active.until > now()
        RETURNING active.turn_id, active.bot_id"
    );
    Ok(query.fetch_all(db).await?.into_iter().map(|told| (told.turn_id, told.bot_id)).collect())
}

pub async fn count_uses(db: &Db, bot_id: Uuid, besides: Option<Uuid>) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM computers_uses
        WHERE bot_id = $1 AND until > now() AND turn_id IS DISTINCT FROM $2"#,
        bot_id,
        besides
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_logins(db: &Db, bot_id: Uuid) -> Result<Vec<Login>> {
    let query = query_as!(
        Login,
        r#"SELECT agent AS "agent: LoginAgent", credential, job_id, changed_at
        FROM computers_logins WHERE bot_id = $1"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_login(db: &Db, bot_id: Uuid, agent: LoginAgent) -> Result<Option<Login>> {
    let query = query_as!(
        Login,
        r#"SELECT agent AS "agent: LoginAgent", credential, job_id, changed_at
        FROM computers_logins WHERE bot_id = $1 AND agent = $2"#,
        bot_id,
        agent as _
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn save_login(
    db: &Db,
    bot_id: Uuid,
    agent: LoginAgent,
    credential: Option<&str>,
    job_id: Option<Uuid>,
) -> Result {
    let query = query!(
        "INSERT INTO computers_logins (bot_id, agent, credential, job_id) VALUES ($1, $2, $3, $4)
        ON CONFLICT (bot_id, agent)
        DO UPDATE SET credential = excluded.credential, job_id = excluded.job_id, changed_at = now()",
        bot_id,
        agent as _,
        credential,
        job_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_login(db: &Db, bot_id: Uuid, agent: LoginAgent) -> Result<bool> {
    let query = query!("DELETE FROM computers_logins WHERE bot_id = $1 AND agent = $2", bot_id, agent as _);
    Ok(query.execute(db).await?.rows_affected() > 0)
}
