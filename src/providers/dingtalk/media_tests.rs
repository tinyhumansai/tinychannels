use super::*;
use crate::providers::http_test_support::HttpsServer;
use tinychannels_bus::channel::SendErrorKind;

fn file(name: &str, mime: &str, bytes: &[u8]) -> FileStep {
    FileStep {
        #[cfg(feature = "lark")]
        kind: tinychannels_bus::MediaKind::Document,
        bytes: bytes.to_vec(),
        mime: mime.into(),
        name: name.into(),
        caption: None,
        duration_ms: None,
    }
}

fn channel(client: reqwest::Client) -> DingTalkChannel {
    DingTalkChannel::with_http_client(
        "app-key".into(),
        "app-secret".into(),
        vec!["alice".into()],
        client,
    )
}

async fn unreachable_api_client() -> reqwest::Client {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    reqwest::Client::builder()
        .no_proxy()
        .resolve("api.dingtalk.com", address)
        .build()
        .unwrap()
}

#[test]
fn empty_files_are_rejected_before_dispatch() {
    let error = validate_file(&file("report.pdf", "application/pdf", b"")).unwrap_err();

    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("10 MiB"));
    assert!(!error.retryable);
    assert!(!error.unsupported);
}

#[test]
fn supported_extensions_are_matched_case_insensitively() {
    assert!(validate_file(&file("REPORT.PDF", "application/pdf", b"%PDF")).is_ok());
    assert_eq!(file_type("archive"), "");
}

#[tokio::test]
async fn invalid_mime_type_fails_before_any_upload_request() {
    let server = HttpsServer::start(|request| panic!("unexpected request: {request:?}")).await;
    let error = channel(server.client.clone())
        .upload_file("token", &file("report.pdf", "not a mime type", b"%PDF"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("MIME"));
    assert!(server.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn unreachable_token_endpoint_is_a_retryable_unsent_failure() {
    let error = channel(unreachable_api_client().await)
        .access_token()
        .await
        .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::Transient);
    assert!(error.retryable);
    assert!(!error.sent_before_error);
}

#[tokio::test]
async fn malformed_and_empty_token_responses_are_rejected() {
    let server = HttpsServer::start(|_| (200, "not json".into())).await;
    let error = channel(server.client.clone())
        .access_token()
        .await
        .unwrap_err();
    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("invalid"));

    let server = HttpsServer::start(|_| (200, r#"{"accessToken":""}"#.into())).await;
    let error = channel(server.client.clone())
        .access_token()
        .await
        .unwrap_err();
    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("empty"));
}

#[tokio::test]
async fn download_is_dropped_when_the_provider_refuses_it() {
    let server = HttpsServer::start(|request| match request.target.as_str() {
        "/v1.0/oauth2/accessToken" => (200, r#"{"accessToken":"token"}"#.into()),
        "/v1.0/robot/messageFiles/download" => (403, "{}".into()),
        other => panic!("unexpected request: {other}"),
    })
    .await;

    let downloaded = channel(server.client.clone())
        .download_media("code", "robot", 1024)
        .await;

    assert!(downloaded.is_none());
    assert_eq!(server.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn download_urls_outside_plain_https_are_not_fetched() {
    let server = HttpsServer::start(|request| match request.target.as_str() {
        "/v1.0/oauth2/accessToken" => (200, r#"{"accessToken":"token"}"#.into()),
        "/v1.0/robot/messageFiles/download" => (
            200,
            r#"{"downloadUrl":"http://files.example.com/voice.amr"}"#.into(),
        ),
        other => panic!("unexpected request: {other}"),
    })
    .await;

    let downloaded = channel(server.client.clone())
        .download_media("code", "robot", 1024)
        .await;

    assert!(downloaded.is_none());
    assert_eq!(server.requests.lock().unwrap().len(), 2);
}
