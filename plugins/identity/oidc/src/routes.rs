use tanuki::http::{Json, Router, get};
use tanuki::prelude::*;

use crate::schema::BrowserSignIn;
use crate::verifier::OidcVerifier;

pub const BROWSER: &str = "/browser";

pub fn router() -> Router {
    Router::new().route(BROWSER, get(browser_sign_in))
}

async fn browser_sign_in(verifier: Dep<OidcVerifier>) -> Json<Option<BrowserSignIn>> {
    Json(verifier.browser_sign_in())
}
