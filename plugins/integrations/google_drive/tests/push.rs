use reqwest::StatusCode;
use tanuki_google_drive::{Endpoints, GoogleDrive};
use tanuki_testing::program::{Program, StandIn};

#[tokio::test]
async fn a_push_shows_its_token_before_anything_is_read() {
    let google = StandIn::open().await;
    let certificates = format!("{}/certificates", google.address);
    let program = Program::start(GoogleDrive::new(Endpoints { certificates, ..Endpoints::default() })).await;

    for authorization in ["", "Basic abc", "Bearer abc"] {
        let mut request = program.web_request("POST", "/events/google_drive");
        request.headers = vec![("authorization".to_owned(), authorization.to_owned())];
        request.body_base64 = "not base64".to_owned();

        let answer = program.receive(&request).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{authorization}");
        assert!(answer.events.is_empty());
    }

    assert!(program.core.paths().is_empty());
    assert!(google.paths().is_empty());
}
