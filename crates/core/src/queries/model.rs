use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::plugin::ModelOffer;
use tanuki::protocol::ModelChoice;

struct OfferedModels {
    runtime: String,
    pool: String,
    models: Json<Vec<ModelChoice>>,
}

pub async fn list_offers(db: &Db) -> Result<Vec<ModelOffer>> {
    let query = query_as!(
        OfferedModels,
        r#"SELECT runtime, pool, models AS "models: _" FROM offered_models ORDER BY runtime, pool"#
    );
    let offers = query.fetch_all(db).await?.into_iter();

    Ok(offers
        .map(|offer| ModelOffer { runtime: offer.runtime, pool: offer.pool, models: offer.models.0 })
        .collect())
}

pub async fn update_offer(db: &Db, offer: &ModelOffer) -> Result<bool> {
    let query = query!(
        "INSERT INTO offered_models (runtime, pool, models) VALUES ($1, $2, $3)
        ON CONFLICT (runtime, pool) DO UPDATE SET models = excluded.models, offered_at = now()
        WHERE offered_models.models IS DISTINCT FROM excluded.models",
        offer.runtime,
        offer.pool,
        Json(&offer.models) as _
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}
