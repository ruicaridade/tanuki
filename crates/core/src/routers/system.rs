use tanuki::http::{AdminUser, Json, Router, get};
use tanuki::prelude::*;

use crate::additions::Additions;
use crate::services::{PartDetail, SystemService};

pub fn router() -> Router {
    Router::new().route("/system", get(read_system))
}

async fn read_system(
    _admin: AdminUser,
    system: Dep<SystemService>,
    context: Dep<Context>,
    additions: Dep<Additions>,
    db: Db,
) -> Result<Json<Vec<PartDetail>>> {
    db.commit().await?;
    Ok(Json(system.inspect(&context, &additions).await))
}
