use std::collections::BTreeSet;
use std::str::FromStr;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use secrecy::{ExposeSecret, SecretString};
use sha2::{Digest, Sha256};
use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection, PgPool};
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::settings::Settings;
use url::Url;

use crate::queries::plugin_database::{self as queries, TableOwner};

pub const RECORD: &str = "tanuki_migrations_";

const PURPOSE: &str = "tanuki plugin database";
const CONNECTIONS: u32 = 20;
const LONGEST_NAME: usize = 40;
const SCRAM_ROUNDS: u32 = 4096;
const REFUSED_LOGIN: [&str; 2] = ["28000", "28P01"];
const NOT_ALLOWED: &str = "42501";

#[derive(Debug, thiserror::Error, Failure)]
pub enum PluginDatabaseError {
    #[error("{plugin} keeps data of its own, so Tanuki needs TANUKI_SECRET_KEY to give it a login")]
    #[failure(permanent, name = "PluginDatabaseKeyMissingError")]
    KeyMissing { plugin: String },
    #[error(
        "{plugin} needs a login of its own in PostgreSQL, and {login:?} may not create one; as an \
         administrator of the server, run ALTER ROLE \"{login}\" CREATEROLE, then `tanuki migrate` again"
    )]
    #[failure(permanent, name = "PluginLoginRefusedError")]
    LoginRefused { plugin: String, login: String },
    #[error(
        "every login may create tables in the schema public, so {plugin} could too; as an administrator \
         of the database, run REVOKE CREATE ON SCHEMA public FROM PUBLIC, then `tanuki migrate` again"
    )]
    #[failure(permanent, name = "PublicSchemaOpenError")]
    PublicSchemaOpen { plugin: String },
    #[error(
        "the tables of {plugin} exist twice, beside Tanuki's own and in the schema {schema}; drop the copy \
         you don't need, with its table {RECORD}{plugin}, then run `tanuki migrate` again"
    )]
    #[failure(permanent, name = "PluginTablesTwiceError")]
    Twice { plugin: String, schema: String },
}

pub struct PluginDatabase {
    plugin: &'static str,
    schema: String,
    role: String,
    password: SecretString,
    database: String,
    core: PgConnectOptions,
    url: Url,
}

impl PluginDatabase {
    pub fn new(settings: &Settings, plugin: &'static str) -> Result<Self> {
        let missing = || PluginDatabaseError::KeyMissing { plugin: plugin.to_owned() };
        let key = settings.secret_key.as_ref().ok_or_else(missing)?;
        let core = PgConnectOptions::from_str(&settings.database_url)?;
        let database = core.get_database().unwrap_or(core.get_username()).to_owned();
        let place = hex::encode(Sha256::digest(format!("{plugin}:{database}")));
        let short: String = plugin.chars().take(LONGEST_NAME).collect();
        let password = sign(key.expose_secret().as_bytes(), &format!("{PURPOSE}:{plugin}:{database}"));

        Ok(Self {
            plugin,
            schema: schema_of(plugin),
            role: format!("plugin_{short}_{}", &place[..8]),
            password: hex::encode(password).into(),
            database,
            core,
            url: Url::parse(&settings.database_url)?,
        })
    }

    pub fn url(&self) -> Result<String> {
        let mut url = self.url.clone();
        let kept: Vec<_> = url
            .query_pairs()
            .filter(|(name, _)| !["user", "password"].contains(&&**name))
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect();
        let unusable = |()| Unexpected::new("TANUKI_DATABASE_URL can't carry another login");

        url.set_username(&self.role).map_err(unusable)?;
        url.set_password(Some(self.password.expose_secret())).map_err(unusable)?;
        url.set_query(None);

        if !kept.is_empty() {
            url.query_pairs_mut().extend_pairs(kept);
        }

        Ok(url.into())
    }

    pub async fn migrate(&self, pool: &PgPool, migrator: &Migrator, plugins: &BTreeSet<&str>) -> Result {
        let db = Db::new(pool.clone());
        queries::lock_plugin_schemas(&db).await?;

        if !self.can_sign_in().await? || !queries::exists_search_path(&db, &self.role).await? {
            self.create_login(&db).await?;
        }

        self.close_public_schema(&db).await?;
        self.move_tables(&db, plugins).await?;
        db.commit().await?;

        let mut connection = self.login().connect().await?;
        migrator.run(&mut connection).await.map_err(Unexpected::new)?;
        connection.close().await?;
        Ok(())
    }

    fn owner(&self) -> TableOwner<'_> {
        TableOwner { schema: &self.schema, role: &self.role }
    }

    fn login(&self) -> PgConnectOptions {
        self.core.clone().username(&self.role).password(self.password.expose_secret())
    }

    async fn can_sign_in(&self) -> Result<bool> {
        match self.login().connect().await {
            Ok(connection) => {
                connection.close().await?;
                Ok(true)
            }
            Err(error) if has_code(&error, &REFUSED_LOGIN) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    async fn create_login(&self, db: &Db) -> Result {
        let login = queries::get_login(db).await?;

        db.nested(self.write_login(db)).await.map_err(|error| {
            if error.find().is_some_and(|error| has_code(error, &[NOT_ALLOWED])) {
                return PluginDatabaseError::LoginRefused { plugin: self.plugin.to_owned(), login }.into();
            }

            error
        })
    }

    async fn write_login(&self, db: &Db) -> Result {
        if !queries::exists_role(db, &self.role).await? {
            queries::create_role(db, &self.role).await?;
        }

        let verifier = scram_verifier(self.password.expose_secret());
        queries::update_role(db, &self.role, &verifier, CONNECTIONS).await?;

        if !queries::may_connect(db, &self.role).await? {
            queries::create_connect_grant(db, &self.database, &self.role).await?;
        }

        queries::update_search_path(db, &self.database, &self.owner()).await
    }

    async fn close_public_schema(&self, db: &Db) -> Result {
        if !queries::may_create_in_public(db, &self.role).await? {
            return Ok(());
        }

        let closed = db.nested(queries::delete_public_create_grant(db)).await;

        match closed {
            Err(error) if !error.find().is_some_and(|error| has_code(error, &[NOT_ALLOWED])) => {
                return Err(error);
            }
            _ => {}
        }

        if queries::may_create_in_public(db, &self.role).await? {
            return Err(PluginDatabaseError::PublicSchemaOpen { plugin: self.plugin.to_owned() }.into());
        }

        Ok(())
    }

    async fn move_tables(&self, db: &Db, plugins: &BTreeSet<&str>) -> Result {
        let (owner, record) = (self.owner(), format!("{RECORD}{}", self.plugin));

        if queries::exists_schema(db, &self.schema).await? {
            queries::update_schema_owner(db, &owner).await?;
        } else {
            queries::create_schema(db, &owner).await?;
        }

        if queries::exists_table(db, &record).await? {
            if queries::exists_table(db, &format!("{}.{record}", self.schema)).await? {
                let (plugin, schema) = (self.plugin.to_owned(), self.schema.clone());
                return Err(PluginDatabaseError::Twice { plugin, schema }.into());
            }

            let prefix = format!("{}_", self.plugin);
            let others = plugins.iter().map(|name| format!("{name}_"));
            let others: Vec<_> =
                others.filter(|other| *other != prefix && other.starts_with(&prefix)).collect();
            let not_own = queries::list_tables_of(db, &others).await?;
            let mut tables = queries::list_tables_of(db, &[prefix]).await?;
            tables.retain(|table| !not_own.contains(table));

            for table in tables.iter().chain([&record]) {
                queries::update_table_schema(db, table, &self.schema).await?;
            }
        }

        for table in queries::list_tables_of_others(db, &owner).await? {
            queries::update_table_owner(db, &table, &owner).await?;
        }

        Ok(())
    }
}

pub fn schema_of(plugin: &str) -> String {
    format!("plugin_{plugin}")
}

fn has_code(error: &sqlx::Error, codes: &[&str]) -> bool {
    let code = error.as_database_error().and_then(|error| error.code());
    code.is_some_and(|code| codes.contains(&&*code))
}

fn scram_verifier(password: &str) -> String {
    let salt = Uuid::new_v4();
    let mut round = sign_parts(password.as_bytes(), &[salt.as_bytes(), &1_u32.to_be_bytes()]);
    let mut salted = round;

    for _ in 1..SCRAM_ROUNDS {
        round = sign_parts(password.as_bytes(), &[&round]);
        salted.iter_mut().zip(round).for_each(|(kept, byte)| *kept ^= byte);
    }

    let stored = Sha256::digest(sign(&salted, "Client Key"));
    let server = sign(&salted, "Server Key");
    let [salt, stored, server] =
        [&salt.as_bytes()[..], &stored, &server].map(|part| BASE64_STANDARD.encode(part));
    format!("SCRAM-SHA-256${SCRAM_ROUNDS}:{salt}${stored}:{server}")
}

fn sign(key: &[u8], text: &str) -> [u8; 32] {
    sign_parts(key, &[text.as_bytes()])
}

fn sign_parts(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let signer = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes a key of any length");
    parts.iter().fold(signer, |signer, part| signer.chain_update(part)).finalize().into_bytes().into()
}
