use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::refusal::{Refusal, Result};

const CONNECTIONS: u32 = 5;

pub fn database() -> Result<PgPool> {
    let address = std::env::var("DATABASE_URL").map_err(|_| Refusal::permanent("DATABASE_URL isn't set"))?;
    let pool = PgPoolOptions::new().max_connections(CONNECTIONS).connect_lazy(&address);
    pool.map_err(|_| Refusal::permanent("DATABASE_URL isn't an address of a PostgreSQL database"))
}
