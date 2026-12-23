use tanuki::http::{CurrentUser, ErrorDetail, Json, OpenApiRouter, routes};
use tanuki::prelude::*;
use tanuki::schema::identity::UserDetail;
use tanuki::services::Identities;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(read_me))
}

#[utoipa::path(
    get,
    path = "/users/me",
    tag = "users",
    responses((status = OK, body = UserDetail), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn read_me(user: CurrentUser, identities: Dep<dyn Identities>, db: Db) -> Result<Json<UserDetail>> {
    db.commit().await?;
    Ok(Json(identities.detail(&user)))
}
