use super::*;
use crate::providers::native::FileStep;

async fn closed_base_url() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    format!("http://{address}")
}

fn channel(base_url: String) -> MattermostChannel {
    MattermostChannel::with_http_client(
        base_url,
        "token".into(),
        None,
        vec!["*".into()],
        true,
        false,
        reqwest::Client::builder().no_proxy().build().unwrap(),
    )
}

fn file(mime: &str) -> FileStep {
    FileStep {
        #[cfg(feature = "lark")]
        kind: tinychannels_bus::MediaKind::Document,
        bytes: b"report".to_vec(),
        mime: mime.into(),
        name: "report.txt".into(),
        caption: None,
        duration_ms: None,
    }
}

#[tokio::test]
async fn invalid_media_type_is_rejected_before_upload() {
    let error = channel(closed_base_url().await)
        .upload_file("channel-1", &file("not a mime type"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(!error.retryable);
    assert!(!error.sent_before_error);
}

#[tokio::test]
async fn unreachable_server_upload_is_retryable_and_unsent() {
    let error = channel(closed_base_url().await)
        .upload_file("channel-1", &file("text/plain"))
        .await
        .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::Transient);
    assert!(error.retryable);
    assert!(!error.sent_before_error);
}

#[tokio::test]
async fn file_lookups_reject_invalid_ids_and_unreachable_servers() {
    let channel = channel(closed_base_url().await);
    let post = serde_json::json!({"metadata": {"files": []}});

    assert!(channel.file_info(&post, "../escape").await.is_none());
    assert!(channel.file_info(&post, "file-1").await.is_none());
    assert!(channel.download_file("file-1", 1024).await.is_none());
}
