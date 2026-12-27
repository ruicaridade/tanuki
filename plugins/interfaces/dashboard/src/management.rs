use axum::extract::{FromRequestParts, Request};
use axum::response::Response;
use tanuki::http::{AdminUser, CoreRoutes, CurrentUser, ErrorDetail, StatusCode, Uri};
use tanuki::prelude::*;
use tower::ServiceExt;

const API: &str = "/api";

pub async fn forward(core: Dep<CoreRoutes>, request: Request) -> Result<Response> {
    let (mut parts, body) = request.into_parts();

    if let Some(uri) = behind_api(&parts.uri) {
        CurrentUser::from_request_parts(&mut parts, &()).await?;
        parts.uri = uri;
        return send(&core, Request::from_parts(parts, body)).await;
    }

    let segments: Vec<_> = parts.uri.path().split('/').skip(1).collect();

    match segments[..] {
        ["connections", ..] | ["bots", _, "connections", ..] => {
            AdminUser::from_request_parts(&mut parts, &()).await?;
        }
        ["bots", _, "skills", _, "file"] => {}
        _ => return Ok(ErrorDetail::response(StatusCode::NOT_FOUND, "Not Found")),
    }

    send(&core, Request::from_parts(parts, body)).await
}

async fn send(core: &CoreRoutes, request: Request) -> Result<Response> {
    let Ok(response) = core.0.clone().oneshot(request).await;
    Ok(response)
}

fn behind_api(uri: &Uri) -> Option<Uri> {
    let target = uri.path_and_query()?.as_str().strip_prefix(API)?;
    let target: Uri = target.starts_with('/').then(|| target.parse().ok())??;
    let mut segments = target.path().split('/').skip(1);

    if (segments.next(), segments.next()) == (Some("plugins"), Some("dashboard")) {
        return None;
    }

    Some(target)
}
