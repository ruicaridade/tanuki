use std::collections::BTreeSet;

use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use rust_embed::Embed;
use tanuki::http::{HeaderMap, OpenApiRouter, Path, header};
use tanuki::prelude::*;

use crate::errors::DashboardError;
use crate::schema::AssetName;
use crate::service::DashboardService;

pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const NONCE: &str = "TANUKI_IMPORT_NONCE";

#[derive(Embed)]
#[folder = "dist"]
#[allow_missing = true]
struct Shell;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new().route("/", get(index)).route("/assets/{asset}", get(asset))
}

async fn index(scope: Scope, dashboard: Dep<DashboardService>) -> Result<Response> {
    let page = Shell::get("index.html").ok_or(DashboardError::Missing)?;
    let nonce = BASE64_URL_SAFE_NO_PAD.encode(rand::random::<[u8; 24]>());
    let policy = page_policy(&nonce, &dashboard.sign_in_origins(&scope).await?);
    let headers = [
        (header::CACHE_CONTROL, "no-cache"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CONTENT_SECURITY_POLICY, &policy),
    ];

    let html = String::from_utf8_lossy(&page.data).replace(NONCE, &nonce);
    Ok((headers, Html(html)).into_response())
}

fn page_policy(nonce: &str, sign_in_origins: &BTreeSet<String>) -> String {
    let reachable: String = sign_in_origins.iter().map(|origin| format!(" {origin}")).collect();

    format!(
        "default-src 'self'; script-src 'self' 'nonce-{nonce}'; style-src 'self' 'unsafe-inline'; \
        img-src 'self' data:; connect-src 'self'{reachable}; form-action 'self'; object-src 'none'; \
        frame-ancestors 'none'; base-uri 'none'"
    )
}

async fn asset(Path(asset): Path<AssetName>, request: HeaderMap) -> Result<Response> {
    let asset = asset.as_str();
    let plain = Shell::get(&format!("assets/{asset}")).ok_or(DashboardError::AssetNotFound)?;
    let headers = [
        (header::CONTENT_TYPE, content_type(asset)),
        (header::CACHE_CONTROL, IMMUTABLE.to_owned()),
        (header::VARY, "Accept-Encoding".to_owned()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
    ];

    let compressed = accepts_brotli(&request).then(|| Shell::get(&format!("assets/{asset}.br"))).flatten();

    Ok(match compressed {
        Some(file) => (headers, [(header::CONTENT_ENCODING, "br")], file.data).into_response(),
        None => (headers, plain.data).into_response(),
    })
}

fn accepts_brotli(request: &HeaderMap) -> bool {
    let accepted = request.get(header::ACCEPT_ENCODING).and_then(|value| value.to_str().ok());
    accepted.unwrap_or_default().split(',').any(|encoding| encoding.trim() == "br")
}

pub fn content_type(file: &str) -> String {
    let guessed = mime_guess::from_path(file).first_or_octet_stream();

    match guessed.type_() {
        mime_guess::mime::TEXT => format!("{guessed}; charset=utf-8"),
        _ => guessed.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_reaches_only_itself_and_the_sign_in_provider() {
        let provider = BTreeSet::from(["https://login.example".to_owned()]);
        let policy = page_policy("abc", &provider);
        let directives: Vec<_> = policy.split("; ").collect();

        assert!(directives.contains(&"connect-src 'self' https://login.example"), "{policy}");
        assert!(directives.contains(&"form-action 'self'"), "{policy}");
        assert!(page_policy("abc", &BTreeSet::new()).contains("connect-src 'self';"));
    }
}
