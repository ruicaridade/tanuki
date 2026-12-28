use tanuki::http::{CurrentUser, Json, LogoutPath, OptionalUser, Router, get};
use tanuki::prelude::*;
use tanuki::schema::avatar::BotAvatar;

use crate::schema::{AvatarLayerDetail, SignInDetail, Workspace};
use crate::service::{self, DashboardService};

pub fn router() -> Router {
    Router::new()
        .route("/sign-in", get(sign_in))
        .route("/workspace", get(workspace))
        .route("/portrait", get(portrait_layers).post(portrait))
}

async fn sign_in(dashboard: Dep<DashboardService>) -> Json<SignInDetail> {
    Json(dashboard.sign_in())
}

async fn workspace(
    OptionalUser(user): OptionalUser,
    dashboard: Dep<DashboardService>,
    scope: Scope,
    db: Db,
) -> Result<Json<Workspace>> {
    let workspace = match user {
        Some(user) => {
            let logout_path = scope.peek::<LogoutPath>().map(|path| path.0.to_owned());
            Workspace::SignedIn(Box::new(dashboard.workspace(&user, logout_path).await?))
        }
        None => Workspace::SignedOut(dashboard.sign_in()),
    };

    db.commit().await?;
    Ok(Json(workspace))
}

async fn portrait_layers(_user: CurrentUser) -> Json<Vec<AvatarLayerDetail>> {
    Json(service::portrait_layers())
}

async fn portrait(_user: CurrentUser, Json(avatar): Json<BotAvatar>) -> Json<String> {
    Json(service::portrait(&avatar))
}
