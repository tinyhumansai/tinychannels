use super::*;
use crate::providers::http_test_support::HttpsServer;
use tinychannels_bus::channel::{ConversationKind, ConversationRef, SendErrorKind};

fn target() -> Target {
    Target {
        channel: tinychannels_bus::ChannelRef {
            id: "qq".into(),
            account_id: None,
        },
        conversation: ConversationRef {
            kind: ConversationKind::Group,
            id: "room".into(),
            ..Default::default()
        },
        reply_to: None,
        thread: None,
    }
}

fn file(mime: &str, size: usize, caption: Option<&str>) -> FileStep {
    FileStep {
        #[cfg(feature = "lark")]
        kind: tinychannels_bus::MediaKind::Image,
        bytes: vec![7; size],
        mime: mime.into(),
        name: "photo.png".into(),
        caption: caption.map(str::to_owned),
        duration_ms: None,
    }
}

#[test]
fn oversized_direct_images_are_rejected_when_classified() {
    let error = file_type(
        &file("image/png", DIRECT_UPLOAD_LIMIT as usize + 1, None),
        false,
    )
    .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("5 MiB"));
    assert_eq!(
        file_type(
            &file("application/pdf", DIRECT_UPLOAD_LIMIT as usize + 1, None),
            false
        )
        .unwrap(),
        4
    );
}

#[tokio::test]
async fn uploads_reject_oversized_files_and_captions_without_network() {
    let server = HttpsServer::start(|request| panic!("unexpected request: {request:?}")).await;
    let channel =
        QQChannel::with_http_client("id".into(), "secret".into(), vec![], server.client.clone());

    let oversized = channel
        .upload(
            &target(),
            &file("image/png", DIRECT_UPLOAD_LIMIT as usize + 1, None),
            1,
        )
        .await
        .unwrap_err();
    assert_eq!(oversized.kind, SendErrorKind::BadFormat);

    let captioned = channel
        .upload(&target(), &file("image/png", 4, Some("look")), 1)
        .await
        .unwrap_err();
    assert!(captioned.unsupported);

    assert!(server.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn uploads_without_a_file_info_are_rejected() {
    let server = HttpsServer::start(|request| {
        if request.target.contains("files") {
            (200, "{}".into())
        } else {
            (
                200,
                serde_json::json!({"access_token": "token", "expires_in": "7200"}).to_string(),
            )
        }
    })
    .await;
    let channel =
        QQChannel::with_http_client("id".into(), "secret".into(), vec![], server.client.clone());

    let error = channel
        .upload(&target(), &file("image/png", 4, Some("  ")), 1)
        .await
        .unwrap_err();

    assert_eq!(error.kind, SendErrorKind::BadFormat);
    assert!(error.message.contains("file_info"));
    assert!(
        server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.target == "/v2/groups/room/files")
    );
}
