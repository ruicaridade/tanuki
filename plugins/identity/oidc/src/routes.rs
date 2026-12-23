use tanuki::http::{Json, OpenApiRouter, routes};
use tanuki::prelude::*;

use crate::schema::BrowserSignIn;
use crate::verifier::OidcVerifier;

pub const BROWSER: &str = "/browser";

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().routes(routes!(browser_sign_in))
}

#[utoipa::path(
    get,
    path = BROWSER,
    tag = "oidc",
    responses((status = OK, body = Option<BrowserSignIn>))
)]
async fn browser_sign_in(verifier: Dep<OidcVerifier>) -> Json<Option<BrowserSignIn>> {
    Json(verifier.browser_sign_in())
}
