use tanuki::axum::body::Body;
use tanuki::axum::extract::Request;
use tanuki::axum::http::StatusCode;
use tanuki_google_drive::GoogleDrive;
use tanuki_testing::rehearsal::{Rehearsal, echo};

#[tokio::test]
async fn a_push_shows_its_token_before_anything_is_read() {
    let rehearsal = Rehearsal::start(echo, |tanuki| tanuki.plugin(GoogleDrive::default())).await;

    for authorization in ["", "Basic abc", "Bearer abc"] {
        let request = Request::post("/events/google_drive").header("authorization", authorization);
        let status = rehearsal.deliver(request.body(Body::from("not a push")).unwrap()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{authorization}");
    }

    rehearsal.stop().await;
}
