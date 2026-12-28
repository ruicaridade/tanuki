use tanuki::http::{CurrentUser, Json, Router, get};
use tanuki::prelude::*;
use tanuki::schema::identity::UserDetail;
use tanuki::services::Identities;

pub fn router() -> Router {
    Router::new().route("/users/me", get(read_me))
}

async fn read_me(user: CurrentUser, identities: Dep<dyn Identities>, db: Db) -> Result<Json<UserDetail>> {
    db.commit().await?;
    Ok(Json(identities.detail(&user)))
}
