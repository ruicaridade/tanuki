use axum::extract::{FromRequestParts, Request};
use axum::response::Response;
use tanuki::http::{AdminUser, CoreRoutes, ErrorDetail, StatusCode};
use tanuki::prelude::*;
use tower::ServiceExt;

pub async fn forward(core: Dep<CoreRoutes>, request: Request) -> Result<Response> {
    let (mut parts, body) = request.into_parts();
    let segments: Vec<_> = parts.uri.path().split('/').skip(1).collect();

    match segments[..] {
        ["connections", ..] | ["bots", _, "connections", ..] => {
            AdminUser::from_request_parts(&mut parts, &()).await?;
        }
        ["bots", _, "skills", _, "file"] => {}
        _ => return Ok(ErrorDetail::response(StatusCode::NOT_FOUND, "Not Found")),
    }

    let Ok(response) = core.0.clone().oneshot(Request::from_parts(parts, body)).await;
    Ok(response)
}
