use sqlx::{AssertSqlSafe, query, query_scalar, raw_sql};
use tanuki::Result;
use tanuki::db::Db;

pub struct TableOwner<'a> {
    pub schema: &'a str,
    pub role: &'a str,
}

pub async fn exists_role(db: &Db, role: &str) -> Result<bool> {
    let query =
        query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1) AS "exists!""#, role);
    Ok(query.fetch_one(db).await?)
}

pub async fn get_login(db: &Db) -> Result<String> {
    Ok(query_scalar!(r#"SELECT current_user::text AS "login!""#).fetch_one(db).await?)
}

pub async fn exists_table(db: &Db, table: &str) -> Result<bool> {
    let query = query_scalar!(r#"SELECT to_regclass($1) IS NOT NULL AS "exists!""#, table);
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_schema(db: &Db, schema: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1) AS "exists!""#,
        schema
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_tables_of(db: &Db, prefixes: &[String]) -> Result<Vec<String>> {
    let query = query_scalar!(
        r#"SELECT relname::text AS "name!" FROM pg_class
        WHERE relnamespace = current_schema()::regnamespace AND relkind IN ('r', 'p')
            AND EXISTS (SELECT 1 FROM unnest($1::text[]) AS prefix WHERE starts_with(relname::text, prefix))
        ORDER BY relname"#,
        prefixes
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_tables_of_others(db: &Db, owner: &TableOwner<'_>) -> Result<Vec<String>> {
    let query = query_scalar!(
        r#"SELECT relname::text AS "name!" FROM pg_class
            JOIN pg_namespace ON pg_namespace.oid = relnamespace
        WHERE nspname = $1 AND relkind IN ('r', 'p') AND pg_get_userbyid(relowner) != $2
        ORDER BY relname"#,
        owner.schema,
        owner.role
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn may_create_in_public(db: &Db, role: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM pg_namespace
            WHERE nspname = 'public' AND has_schema_privilege($1::text, oid, 'CREATE')
        ) AS "allowed!""#,
        role
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn may_connect(db: &Db, role: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT has_database_privilege($1, current_database(), 'CONNECT') AS "allowed!""#,
        role
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn lock_plugin_schemas(db: &Db) -> Result {
    query!("SELECT pg_advisory_xact_lock(hashtext('tanuki plugin schemas'))").execute(db).await?;
    query_scalar!("SELECT set_config('lock_timeout', '60s', true)").fetch_one(db).await?;
    Ok(())
}

pub async fn create_role(db: &Db, role: &str) -> Result {
    run(db, format!(r#"CREATE ROLE "{role}""#)).await
}

pub async fn update_role(db: &Db, role: &str, verifier: &str, connections: u32) -> Result {
    let changes = format!("LOGIN PASSWORD '{verifier}' CONNECTION LIMIT {connections}");
    run(db, format!(r#"ALTER ROLE "{role}" {changes}; GRANT "{role}" TO CURRENT_USER"#)).await
}

pub async fn exists_search_path(db: &Db, role: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM pg_db_role_setting
                JOIN pg_roles ON pg_roles.oid = setrole
                JOIN pg_database ON pg_database.oid = setdatabase
            WHERE rolname = $1 AND datname = current_database()
                AND EXISTS (SELECT 1 FROM unnest(setconfig) AS setting WHERE setting LIKE 'search_path=%')
        ) AS "exists!""#,
        role
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_search_path(db: &Db, database: &str, owner: &TableOwner<'_>) -> Result {
    let TableOwner { schema, role } = owner;
    let database = database.replace('"', r#""""#);
    run(db, format!(r#"ALTER ROLE "{role}" IN DATABASE "{database}" SET search_path = "{schema}""#)).await
}

pub async fn create_connect_grant(db: &Db, database: &str, role: &str) -> Result {
    let database = database.replace('"', r#""""#);
    run(db, format!(r#"GRANT CONNECT ON DATABASE "{database}" TO "{role}""#)).await
}

pub async fn delete_public_create_grant(db: &Db) -> Result {
    run(db, "REVOKE CREATE ON SCHEMA public FROM PUBLIC".to_owned()).await
}

pub async fn create_schema(db: &Db, owner: &TableOwner<'_>) -> Result {
    let TableOwner { schema, role } = owner;
    run(db, format!(r#"CREATE SCHEMA "{schema}" AUTHORIZATION "{role}""#)).await
}

pub async fn update_schema_owner(db: &Db, owner: &TableOwner<'_>) -> Result {
    let TableOwner { schema, role } = owner;
    run(db, format!(r#"ALTER SCHEMA "{schema}" OWNER TO "{role}""#)).await
}

pub async fn update_table_schema(db: &Db, table: &str, schema: &str) -> Result {
    run(db, format!(r#"ALTER TABLE "{table}" SET SCHEMA "{schema}""#)).await
}

pub async fn update_table_owner(db: &Db, table: &str, owner: &TableOwner<'_>) -> Result {
    let TableOwner { schema, role } = owner;
    run(db, format!(r#"ALTER TABLE "{schema}"."{table}" OWNER TO "{role}""#)).await
}

async fn run(db: &Db, statement: String) -> Result {
    raw_sql(AssertSqlSafe(statement)).execute(db).await?;
    Ok(())
}
